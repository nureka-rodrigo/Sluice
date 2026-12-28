// Counts what each process sends and receives.
//
// The hooks on kernel functions run in the process that sends or receives, so
// they know its PID. Structures are declared with only the fields read here:
// `preserve_access_index` has the loader fit each access to the running
// kernel. The layouts of maps and events are mirrored in src/ebpf.rs.

#include <linux/bpf.h>
#include <linux/types.h>
#include <stdbool.h>

#include <bpf/bpf_helpers.h>
#include <bpf/bpf_core_read.h>
#include <bpf/bpf_endian.h>
#include <bpf/bpf_tracing.h>

char LICENSE[] SEC("license") = "GPL";

#define AF_INET 2
#define AF_INET6 10
#define ETH_P_IP 0x0800
#define ETH_P_IPV6 0x86DD
#define IPPROTO_TCP 6
#define IPPROTO_UDP 17
#define DNS_PORT 53

#pragma clang attribute push(__attribute__((preserve_access_index)), apply_to = record)

struct in6_addr {
	union {
		__u8 u6_addr8[16];
	} in6_u;
};

struct sock_common {
	__be32 skc_daddr;
	__be32 skc_rcv_saddr;
	__be16 skc_dport;
	unsigned short skc_family;
	struct in6_addr skc_v6_daddr;
	struct in6_addr skc_v6_rcv_saddr;
};

struct sock {
	struct sock_common __sk_common;
};

struct inet_sock {
	__be16 inet_sport;
};

struct tcp_sock {
	__u32 copied_seq;
	__u32 rcv_nxt;
	__u64 bytes_received;
};

struct msghdr {
	void *msg_name;
};

struct sk_buff {
	__be16 protocol;
	__u16 transport_header;
	__u16 network_header;
	unsigned char *head;
};

#pragma clang attribute pop

// What user space hands to sendto(). Fixed layouts, not the kernel's to change.
struct to_v4 {
	__u16 family;
	__be16 port;
	__u8 addr[4];
};

struct to_v6 {
	__u16 family;
	__be16 port;
	__be32 flowinfo;
	__u8 addr[16];
};

// An IPv4 address is kept as `::ffff:a.b.c.d`.
struct address {
	__u8 bytes[16];
};

struct flow {
	__u32 pid;
	struct address remote;
	__u16 local_port;
	__u16 remote_port;
	__u32 protocol;
};

struct moved {
	__u64 down;
	__u64 up;
};

struct process {
	struct moved tcp;
	struct moved udp;
};

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 16384);
	__type(key, struct flow);
	__type(value, struct moved);
} FLOWS SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 16384);
	__type(key, __u32);
	__type(value, struct process);
} PROCESSES SEC(".maps");

// Packets of flows that FLOWS had no room for.
struct {
	__uint(type, BPF_MAP_TYPE_ARRAY);
	__uint(max_entries, 1);
	__type(key, __u32);
	__type(value, __u64);
} UNTRACKED SEC(".maps");

// How far each TCP socket had been read when last looked at.
struct {
	__uint(type, BPF_MAP_TYPE_SK_STORAGE);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__type(key, int);
	__type(value, __u32);
} READ_TO SEC(".maps");

// Who asked a DNS server something, by socket.
struct {
	__uint(type, BPF_MAP_TYPE_LRU_HASH);
	__uint(max_entries, 1024);
	__type(key, __u64);
	__type(value, __u32);
} ASKED SEC(".maps");

#define ANSWER_BYTES 1024

enum event_kind {
	FIRST_TRAFFIC = 1,
	DNS_ANSWER = 2,
};

struct first_traffic {
	__u32 kind;
	__u32 pid;
};

struct dns_answer {
	__u32 kind;
	__u32 pid;
	__u32 length;
	__u8 message[ANSWER_BYTES];
};

struct {
	__uint(type, BPF_MAP_TYPE_RINGBUF);
	__uint(max_entries, 256 * 1024);
} EVENTS SEC(".maps");

static __always_inline void set_v4(struct address *to, const __u8 *from)
{
	__builtin_memset(to->bytes, 0, 10);
	to->bytes[10] = 0xff;
	to->bytes[11] = 0xff;
	__builtin_memcpy(to->bytes + 12, from, 4);
}

static __always_inline bool is_v4(const struct address *a)
{
	for (int i = 0; i < 10; i++)
		if (a->bytes[i])
			return false;
	return a->bytes[10] == 0xff && a->bytes[11] == 0xff;
}

static __always_inline bool is_loopback(const struct address *a)
{
	if (is_v4(a))
		return a->bytes[12] == 127;
	for (int i = 0; i < 15; i++)
		if (a->bytes[i])
			return false;
	return a->bytes[15] == 1;
}

static __always_inline bool same(const struct address *a, const struct address *b)
{
	for (int i = 0; i < 16; i++)
		if (a->bytes[i] != b->bytes[i])
			return false;
	return true;
}

// The far end that `sk` is connected to, and its own address.
static __always_inline bool ends(struct sock *sk, struct address *remote, struct address *local,
				 __u16 *port)
{
	__u16 family = BPF_CORE_READ(sk, __sk_common.skc_family);

	if (family == AF_INET) {
		__be32 to = BPF_CORE_READ(sk, __sk_common.skc_daddr);
		__be32 from = BPF_CORE_READ(sk, __sk_common.skc_rcv_saddr);

		set_v4(remote, (const __u8 *)&to);
		set_v4(local, (const __u8 *)&from);
	} else if (family == AF_INET6) {
		BPF_CORE_READ_INTO(remote, sk, __sk_common.skc_v6_daddr);
		BPF_CORE_READ_INTO(local, sk, __sk_common.skc_v6_rcv_saddr);
	} else {
		return false;
	}
	*port = bpf_ntohs(BPF_CORE_READ(sk, __sk_common.skc_dport));
	return true;
}

static __always_inline void add(struct moved *to, __u64 down, __u64 up)
{
	if (down)
		__sync_fetch_and_add(&to->down, down);
	if (up)
		__sync_fetch_and_add(&to->up, up);
}

static __always_inline void add_to_process(__u32 pid, __u32 protocol, __u64 down, __u64 up)
{
	struct process *known = bpf_map_lookup_elem(&PROCESSES, &pid);

	if (!known) {
		struct process none = {};
		struct first_traffic *event;

		if (!bpf_map_update_elem(&PROCESSES, &pid, &none, BPF_NOEXIST)) {
			event = bpf_ringbuf_reserve(&EVENTS, sizeof(*event), 0);
			if (event) {
				event->kind = FIRST_TRAFFIC;
				event->pid = pid;
				bpf_ringbuf_submit(event, 0);
			}
		}
		known = bpf_map_lookup_elem(&PROCESSES, &pid);
		if (!known)
			return;
	}
	add(protocol == IPPROTO_TCP ? &known->tcp : &known->udp, down, up);
}

static __always_inline void count(struct sock *sk, __u32 protocol, const struct address *remote,
				  __u16 remote_port, __u64 down, __u64 up)
{
	struct flow key = {};
	struct moved *known;
	__u32 pid = bpf_get_current_pid_tgid() >> 32;

	if (is_loopback(remote))
		return;
	add_to_process(pid, protocol, down, up);

	key.pid = pid;
	key.remote = *remote;
	// Not `skc_num`: that is cleared when the connection has ended, and there
	// can still be data to read then.
	key.local_port = bpf_ntohs(BPF_CORE_READ((struct inet_sock *)sk, inet_sport));
	key.remote_port = remote_port;
	key.protocol = protocol;
	known = bpf_map_lookup_elem(&FLOWS, &key);
	if (!known) {
		struct moved none = {};

		bpf_map_update_elem(&FLOWS, &key, &none, BPF_NOEXIST);
		known = bpf_map_lookup_elem(&FLOWS, &key);
	}
	if (known) {
		add(known, down, up);
	} else {
		__u32 first = 0;
		__u64 *untracked = bpf_map_lookup_elem(&UNTRACKED, &first);

		if (untracked)
			__sync_fetch_and_add(untracked, 1);
	}
}

static __always_inline void count_tcp(struct sock *sk, __u64 down, __u64 up)
{
	struct address remote, local;
	__u16 port;

	// A connection from this PC to one of its own addresses never leaves it.
	if (ends(sk, &remote, &local, &port) && !same(&remote, &local))
		count(sk, IPPROTO_TCP, &remote, port, down, up);
}

SEC("fexit/tcp_sendmsg")
int BPF_PROG(tcp_sent, struct sock *sk, struct msghdr *msg, unsigned long size, int sent)
{
	if (sent > 0)
		count_tcp(sk, 0, sent);
	return 0;
}

// sendfile() on kernels before 6.5. Later ones use tcp_sendmsg for it.
SEC("fexit/tcp_sendpage")
int BPF_PROG(tcp_sent_page, struct sock *sk, void *page, int offset, unsigned long size, int flags,
	     int sent)
{
	if (sent > 0)
		count_tcp(sk, 0, sent);
	return 0;
}

// Runs one or more times for each read, and also when a program only peeks,
// with `copied` counting from the start of the call. So the position the
// socket has been read to is compared instead.
SEC("fentry/tcp_cleanup_rbuf")
int BPF_PROG(tcp_received, struct sock *sk, int copied)
{
	struct tcp_sock *tcp = (struct tcp_sock *)sk;
	__u32 now, moved;
	__u32 *before;

	if (copied <= 0)
		return 0;
	now = BPF_CORE_READ(tcp, copied_seq);
	before = bpf_sk_storage_get(&READ_TO, sk, 0, 0);
	if (before) {
		moved = now - *before;
		*before = now;
	} else {
		// Seen for the first time, so from where the connection started.
		moved = now - (BPF_CORE_READ(tcp, rcv_nxt) -
			       (__u32)BPF_CORE_READ(tcp, bytes_received));
		bpf_sk_storage_get(&READ_TO, sk, &now, BPF_SK_STORAGE_GET_F_CREATE);
	}
	// More than that is from before Sluice was started, or is the end of the
	// connection, which takes up a place too.
	if (moved > (__u32)copied)
		moved = copied;
	if (moved)
		count_tcp(sk, moved, 0);
	return 0;
}

static __always_inline void count_udp_sent(struct sock *sk, struct msghdr *msg, int sent,
					   bool v6_call)
{
	struct address remote, local;
	__u16 port;
	void *name = BPF_CORE_READ(msg, msg_name);

	if (name) {
		__u16 family = 0;

		bpf_probe_read_kernel(&family, sizeof(family), name);
		if (family == AF_INET6) {
			struct to_v6 to;

			if (bpf_probe_read_kernel(&to, sizeof(to), name))
				return;
			__builtin_memcpy(remote.bytes, to.addr, 16);
			port = bpf_ntohs(to.port);
		} else {
			struct to_v4 to;

			// Programs may leave out the family for IPv4.
			if (bpf_probe_read_kernel(&to, sizeof(to), name))
				return;
			set_v4(&remote, to.addr);
			port = bpf_ntohs(to.port);
		}
	} else if (!ends(sk, &remote, &local, &port)) {
		return;
	}
	// The IPv6 call hands IPv4 destinations on to the IPv4 one, which is
	// hooked as well.
	if (v6_call && is_v4(&remote))
		return;
	if (port == DNS_PORT) {
		__u64 socket = bpf_get_socket_cookie(sk);
		__u32 pid = bpf_get_current_pid_tgid() >> 32;

		bpf_map_update_elem(&ASKED, &socket, &pid, BPF_ANY);
	}
	count(sk, IPPROTO_UDP, &remote, port, 0, sent);
}

SEC("fexit/udp_sendmsg")
int BPF_PROG(udp_sent, struct sock *sk, struct msghdr *msg, unsigned long size, int sent)
{
	if (sent > 0)
		count_udp_sent(sk, msg, sent, false);
	return 0;
}

SEC("fexit/udpv6_sendmsg")
int BPF_PROG(udp6_sent, struct sock *sk, struct msghdr *msg, unsigned long size, int sent)
{
	if (sent > 0)
		count_udp_sent(sk, msg, sent, true);
	return 0;
}

// `length` is negative for a program that only peeks.
SEC("fentry/skb_consume_udp")
int BPF_PROG(udp_received, struct sock *sk, struct sk_buff *skb, int length)
{
	struct address remote;
	unsigned char *head, *ip;
	__u16 protocol;
	__be16 port = 0;

	if (length <= 0)
		return 0;
	head = BPF_CORE_READ(skb, head);
	ip = head + BPF_CORE_READ(skb, network_header);
	protocol = bpf_ntohs(BPF_CORE_READ(skb, protocol));
	if (protocol == ETH_P_IP) {
		__u8 from[4];

		if (bpf_probe_read_kernel(from, sizeof(from), ip + 12))
			return 0;
		set_v4(&remote, from);
	} else if (protocol == ETH_P_IPV6) {
		if (bpf_probe_read_kernel(remote.bytes, 16, ip + 8))
			return 0;
	} else {
		return 0;
	}
	bpf_probe_read_kernel(&port, sizeof(port), head + BPF_CORE_READ(skb, transport_header));
	count(sk, IPPROTO_UDP, &remote, bpf_ntohs(port), length, 0);
	return 0;
}

// Copies DNS answers out for host names. Every packet passes: the program
// always returns 1.
SEC("cgroup_skb/ingress")
int dns_answers(struct __sk_buff *skb)
{
	struct dns_answer *event;
	__u32 udp, start, length;
	__u8 first, protocol;
	__be16 port;
	__u64 socket;
	__u32 *pid;

	if (bpf_skb_load_bytes(skb, 0, &first, 1))
		return 1;
	if (first >> 4 == 4) {
		if (bpf_skb_load_bytes(skb, 9, &protocol, 1))
			return 1;
		udp = (first & 0x0f) * 4;
	} else {
		if (bpf_skb_load_bytes(skb, 6, &protocol, 1))
			return 1;
		udp = 40;
	}
	if (protocol != IPPROTO_UDP || bpf_skb_load_bytes(skb, udp, &port, sizeof(port)) ||
	    port != bpf_htons(DNS_PORT))
		return 1;

	start = udp + 8;
	if (skb->len <= start)
		return 1;
	length = skb->len - start;
	if (length > ANSWER_BYTES)
		length = ANSWER_BYTES;

	event = bpf_ringbuf_reserve(&EVENTS, sizeof(*event), 0);
	if (!event)
		return 1;
	socket = bpf_get_socket_cookie(skb);
	pid = bpf_map_lookup_elem(&ASKED, &socket);
	event->kind = DNS_ANSWER;
	event->pid = pid ? *pid : 0;
	event->length = length;
	// The verifier has to see the bounds on the value that is used.
	asm volatile("" : "+r"(length));
	if (length == 0 || length > ANSWER_BYTES ||
	    bpf_skb_load_bytes(skb, start, event->message, length)) {
		bpf_ringbuf_discard(event, 0);
		return 1;
	}
	bpf_ringbuf_submit(event, 0);
	return 1;
}
