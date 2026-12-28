// Cuts programs off from the network and caps their uploads.
//
// Each socket is marked with the program that made or connected it, as its
// packets are not always sent and received by that process. The layouts of
// maps and records are mirrored in src/kernel.rs.

#include <linux/bpf.h>
#include <linux/types.h>
#include <stdbool.h>

#include <bpf/bpf_helpers.h>
#include <bpf/bpf_core_read.h>
#include <bpf/bpf_endian.h>

char LICENSE[] SEC("license") = "GPL";

#define AF_INET 2
#define AF_INET6 10
#define IPPROTO_UDP 17
#define IPPROTO_ICMPV6 58
#define SOL_SOCKET 1
#define SO_MAX_PACING_RATE 47
#define NO_PACING 0xffffffff
#define NS_PER_S 1000000000ULL
// How far behind an app may be before its packets are refused.
#define MAX_BEHIND_NS 200000000ULL
// In every network namespace.
#define LOOPBACK_IFINDEX 1

#pragma clang attribute push(__attribute__((preserve_access_index)), apply_to = record)

struct super_block {
	__u32 s_dev;
};

struct inode {
	unsigned long i_ino;
	__u32 i_generation;
	struct super_block *i_sb;
};

struct file {
	struct inode *f_inode;
};

struct mm_struct {
	struct file *exe_file;
};

struct task_struct {
	int pid;
	int tgid;
	struct mm_struct *mm;
};

struct sock_common {
	unsigned short skc_family;
};

struct sock {
	struct sock_common __sk_common;
};

struct socket {
	struct sock *sk;
};

struct tcp_sock;
struct seq_file;

struct bpf_iter_meta {
	__bpf_md_ptr(struct seq_file *, seq);
};

struct bpf_iter__task {
	__bpf_md_ptr(struct bpf_iter_meta *, meta);
	__bpf_md_ptr(struct task_struct *, task);
};

struct bpf_iter__task_file {
	__bpf_md_ptr(struct bpf_iter_meta *, meta);
	__bpf_md_ptr(struct task_struct *, task);
	__u32 fd;
	__bpf_md_ptr(struct file *, file);
};

struct bpf_iter__tcp {
	__bpf_md_ptr(struct bpf_iter_meta *, meta);
	__bpf_md_ptr(struct sock_common *, sk_common);
};

#pragma clang attribute pop

// A file, whatever it is called. The generation tells files apart that have
// had the same number, and those of two Btrfs subvolumes.
struct program {
	__u32 device;
	__u32 generation;
	__u64 inode;
};

struct limit {
	__u32 blocked;
	// Which of APPS and QUEUES is its own.
	__u32 app;
};

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 8192);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__type(key, struct program);
	__type(value, struct limit);
} FILES SEC(".maps");

// What the files are for. Only user space reads it, after a restart of the
// service.
struct app {
	__u64 rate;
	__u32 blocked;
	__u32 length;
	__u8 path[4096];
};

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 1024);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__type(key, __u32);
	__type(value, struct app);
} APPS SEC(".maps");

// All that an app uploads goes through one queue, however many processes and
// connections it has.
struct queue {
	struct bpf_spin_lock lock;
	__u32 unused;
	// Bytes a second, or 0 for no cap.
	__u64 rate;
	// When a line of that speed would have sent all that went out so far.
	__u64 empty_at;
};

struct {
	__uint(type, BPF_MAP_TYPE_ARRAY);
	__uint(max_entries, 1024);
	__type(key, __u32);
	__type(value, struct queue);
} QUEUES SEC(".maps");

// Whether everything is cut off.
struct {
	__uint(type, BPF_MAP_TYPE_ARRAY);
	__uint(max_entries, 1);
	__type(key, __u32);
	__type(value, __u32);
} LOCKDOWN SEC(".maps");

// Connections that a socket accepts have the owner of that socket.
struct {
	__uint(type, BPF_MAP_TYPE_SK_STORAGE);
	__uint(map_flags, BPF_F_NO_PREALLOC | BPF_F_CLONE);
	__type(key, int);
	__type(value, struct program);
} OWNER SEC(".maps");

// The connections that were slowed down here.
struct {
	__uint(type, BPF_MAP_TYPE_SK_STORAGE);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__type(key, int);
	__type(value, __u32);
} PACED SEC(".maps");

static __always_inline bool file_id(struct file *file, struct program *to)
{
	struct inode *inode;

	if (!file)
		return false;
	inode = BPF_CORE_READ(file, f_inode);
	if (!inode)
		return false;
	to->device = BPF_CORE_READ(inode, i_sb, s_dev);
	to->generation = BPF_CORE_READ(inode, i_generation);
	to->inode = BPF_CORE_READ(inode, i_ino);
	return true;
}

// The kernel's own threads have no program.
static __always_inline bool program_of(struct task_struct *task, struct program *to)
{
	return file_id(BPF_CORE_READ(task, mm, exe_file), to);
}

static __always_inline bool locked_down(void)
{
	__u32 first = 0;
	__u32 *on = bpf_map_lookup_elem(&LOCKDOWN, &first);

	return on && *on;
}

static __always_inline bool blocked(const struct program *program)
{
	struct limit *limit = bpf_map_lookup_elem(&FILES, program);

	return limit && limit->blocked;
}

// Bytes a second, or 0 for no cap.
static __always_inline __u32 rate_of(const struct program *program)
{
	struct limit *limit = bpf_map_lookup_elem(&FILES, program);
	struct queue *queue;
	__u32 app;

	if (!limit)
		return 0;
	app = limit->app;
	queue = bpf_map_lookup_elem(&QUEUES, &app);
	return queue ? queue->rate : 0;
}

SEC("cgroup/sock_create")
int made(struct bpf_sock *sk)
{
	struct program me = {};

	if (program_of((struct task_struct *)bpf_get_current_task(), &me))
		bpf_sk_storage_get(&OWNER, sk, &me, BPF_SK_STORAGE_GET_F_CREATE);
	return 1;
}

// Refusing here tells the program at once. Without it, it would wait for an
// answer that never comes.
static __always_inline int connecting(struct bpf_sock_addr *ctx, bool to_self)
{
	struct program me = {};
	struct program *owner;
	struct bpf_sock *sk = ctx->sk;
	__u16 port = bpf_ntohs(ctx->user_port);

	if (!program_of((struct task_struct *)bpf_get_current_task(), &me))
		return 1;
	// A socket can come from another program, such as the one that started
	// this one.
	if (sk) {
		owner = bpf_sk_storage_get(&OWNER, sk, &me, BPF_SK_STORAGE_GET_F_CREATE);
		if (owner)
			*owner = me;
	}
	if (to_self)
		return 1;
	if (locked_down())
		return ctx->protocol == IPPROTO_UDP && (port == 67 || port == 547);
	return !blocked(&me);
}

static __always_inline bool self_v4(__be32 address)
{
	return !address || bpf_ntohl(address) >> 24 == 127;
}

SEC("cgroup/connect4")
int connect4(struct bpf_sock_addr *ctx)
{
	return connecting(ctx, self_v4(ctx->user_ip4));
}

SEC("cgroup/connect6")
int connect6(struct bpf_sock_addr *ctx)
{
	__be32 a = ctx->user_ip6[0], b = ctx->user_ip6[1];
	__be32 c = ctx->user_ip6[2], d = ctx->user_ip6[3];
	bool to_self = false;

	if (!a && !b) {
		if (c == bpf_htonl(0xffff))
			to_self = self_v4(d);
		else if (!c)
			to_self = !d || d == bpf_htonl(1);
	}
	return connecting(ctx, to_self);
}

// What keeps this PC's address while everything is cut off: DHCP, and how
// IPv6 finds its neighbours. Without it, the network would need a while to
// come back.
static __always_inline bool keeps_address(struct __sk_buff *skb, bool out)
{
	__u8 first, protocol, type;
	__be16 ports[2];
	__u16 client, server;
	__u32 at;
	bool v4;

	if (bpf_skb_load_bytes(skb, 0, &first, 1))
		return false;
	v4 = first >> 4 == 4;
	if (bpf_skb_load_bytes(skb, v4 ? 9 : 6, &protocol, 1))
		return false;
	at = v4 ? (first & 0x0f) * 4 : 40;
	if (!v4 && protocol == IPPROTO_ICMPV6)
		return !bpf_skb_load_bytes(skb, at, &type, 1) && type >= 133 && type <= 136;
	if (protocol != IPPROTO_UDP || bpf_skb_load_bytes(skb, at, ports, sizeof(ports)))
		return false;
	client = bpf_ntohs(out ? ports[0] : ports[1]);
	server = bpf_ntohs(out ? ports[1] : ports[0]);
	return v4 ? client == 68 && server == 67 : client == 546 && server == 547;
}

// 1 lets a packet go. 2 refuses it and says that the line is full, which is
// not an error to the program that sent it.
static __always_inline int queued(struct __sk_buff *skb, __u32 app)
{
	struct queue *queue = bpf_map_lookup_elem(&QUEUES, &app);
	__u64 rate, now, cost;
	bool pass;

	if (!queue)
		return 1;
	rate = queue->rate;
	if (!rate)
		return 1;
	cost = skb->len * NS_PER_S / rate;
	now = bpf_ktime_get_ns();
	bpf_spin_lock(&queue->lock);
	if (queue->empty_at < now)
		queue->empty_at = now;
	pass = queue->empty_at - now < MAX_BEHIND_NS;
	if (pass)
		queue->empty_at += cost;
	bpf_spin_unlock(&queue->lock);
	return pass ? 1 : 2;
}

static __always_inline int packet(struct __sk_buff *skb, bool out)
{
	struct limit *limit;
	struct program program;
	struct program *owner;
	struct bpf_sock *sk;

	// What stays on this PC, also when it goes to its own address.
	if (skb->ifindex == LOOPBACK_IFINDEX)
		return 1;
	if (locked_down())
		return keeps_address(skb, out);
	sk = skb->sk;
	if (!sk)
		return 1;
	sk = bpf_sk_fullsock(sk);
	if (!sk)
		return 1;
	owner = bpf_sk_storage_get(&OWNER, sk, 0, 0);
	if (!owner)
		return 1;
	program = *owner;
	limit = bpf_map_lookup_elem(&FILES, &program);
	if (!limit)
		return 1;
	if (limit->blocked)
		return 0;
	return out ? queued(skb, limit->app) : 1;
}

SEC("cgroup_skb/egress")
int sending(struct __sk_buff *skb)
{
	return packet(skb, true);
}

SEC("cgroup_skb/ingress")
int receiving(struct __sk_buff *skb)
{
	return packet(skb, false);
}

// Spreads the packets of a new connection out, so that few are refused.
SEC("sockops")
int connected(struct bpf_sock_ops *ops)
{
	struct program program;
	struct program *owner;
	struct bpf_sock *sk;
	__u32 rate;

	if (ops->op != BPF_SOCK_OPS_ACTIVE_ESTABLISHED_CB &&
	    ops->op != BPF_SOCK_OPS_PASSIVE_ESTABLISHED_CB)
		return 1;
	sk = ops->sk;
	if (!sk)
		return 1;
	owner = bpf_sk_storage_get(&OWNER, sk, 0, 0);
	if (!owner)
		return 1;
	program = *owner;
	rate = rate_of(&program);
	if (rate && !bpf_setsockopt(ops, SOL_SOCKET, SO_MAX_PACING_RATE, &rate, sizeof(rate)))
		bpf_sk_storage_get(&PACED, sk, &rate, BPF_SK_STORAGE_GET_F_CREATE);
	return 1;
}

struct record {
	// A process, or a file that the reader has open.
	__u32 number;
	__u32 unused;
	struct program program;
};

// Every process and its program.
SEC("iter/task")
int processes(struct bpf_iter__task *ctx)
{
	struct task_struct *task = ctx->task;
	struct record out = {};

	if (!task)
		return 0;
	out.number = BPF_CORE_READ(task, tgid);
	if (BPF_CORE_READ(task, pid) != out.number || !program_of(task, &out.program))
		return 0;
	bpf_seq_write(ctx->meta->seq, &out, sizeof(out));
	return 0;
}

// The files that the reader has open.
SEC("iter/task_file")
int own_files(struct bpf_iter__task_file *ctx)
{
	struct task_struct *task = ctx->task;
	struct file *file = ctx->file;
	struct record out = {};

	if (!task || !file)
		return 0;
	if (BPF_CORE_READ(task, tgid) != bpf_get_current_pid_tgid() >> 32)
		return 0;
	out.number = ctx->fd;
	if (file_id(file, &out.program))
		bpf_seq_write(ctx->meta->seq, &out, sizeof(out));
	return 0;
}

// Marks the sockets that were there before `made` was. Of the processes that
// share one, the last one started counts: a service, not systemd.
SEC("iter/task_file")
int open_sockets(struct bpf_iter__task_file *ctx)
{
	struct task_struct *task = ctx->task;
	struct file *file = ctx->file;
	struct program me = {};
	struct program *owner;
	struct socket *socket;
	struct sock *sk;
	__u16 family;

	if (!task || !file)
		return 0;
	socket = bpf_sock_from_file(file);
	if (!socket)
		return 0;
	sk = socket->sk;
	if (!sk)
		return 0;
	family = BPF_CORE_READ(sk, __sk_common.skc_family);
	if ((family != AF_INET && family != AF_INET6) || !program_of(task, &me))
		return 0;
	owner = bpf_sk_storage_get(&OWNER, sk, &me, BPF_SK_STORAGE_GET_F_CREATE);
	if (owner)
		*owner = me;
	return 0;
}

// The same for the connections that are open when a cap changes. One that was
// never slowed down here is left as its program wants it.
SEC("iter/tcp")
int open_connections(struct bpf_iter__tcp *ctx)
{
	struct sock_common *sk = ctx->sk_common;
	struct program program;
	struct program *owner;
	struct tcp_sock *tcp;
	__u32 *paced;
	__u32 rate;

	if (!sk)
		return 0;
	tcp = bpf_skc_to_tcp_sock(sk);
	if (!tcp)
		return 0;
	owner = bpf_sk_storage_get(&OWNER, tcp, 0, 0);
	if (!owner)
		return 0;
	program = *owner;
	rate = rate_of(&program);
	paced = bpf_sk_storage_get(&PACED, tcp, &rate, rate ? BPF_SK_STORAGE_GET_F_CREATE : 0);
	if (!paced)
		return 0;
	*paced = rate;
	if (!rate) {
		bpf_sk_storage_delete(&PACED, tcp);
		rate = NO_PACING;
	}
	bpf_setsockopt(tcp, SOL_SOCKET, SO_MAX_PACING_RATE, &rate, sizeof(rate));
	return 0;
}
