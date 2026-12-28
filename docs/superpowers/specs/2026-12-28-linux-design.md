# Linux design

Date: 2026-12-28. Replaces the monitoring-only design of 2026-12-27. Scope, phases, the pause of releases, the packages and the test machine are user decisions. The rest was approved with the plan on the same day.

## Intent

People on Linux get the Sluice that people on Windows have. The work is divided into phases that are merged as they are finished, and nothing is released, for any system, until all of them are done *(user decision)*.

**Goals:** every feature of Sluice 1.2.0 on Windows, `.deb` and `.rpm` packages, and no change for people on Windows.

**Non-goals:** what Windows lacks too (download caps, priority mode, ask to connect). AppImage, ARM64 and systems without systemd.

**Anti-goals:** showing something that does not work. A service that guesses: if traffic cannot be measured, it says why and stops. Touching the firewall rules or network settings of the user.

## Where Linux differs

| Windows | Linux |
|---|---|
| Traffic from ETW | eBPF: a small C file built with clang, loaded with `aya` |
| Block through Windows Firewall | eBPF on the root cgroup, matching the program file. Open connections are cut too |
| Upload cap through QoS | A rate limiter in the same eBPF programs, tested before anything is built on it |
| Limits hold while the service is stopped | The same, until a restart. After a restart they need the service |
| Admin prompt | The desktop's password prompt (`pkexec`), each time |
| "Not signed by a publisher" | "Not from a package of this system", or "changed since it was installed" |
| Services behind `svchost` | The systemd service a process belongs to |
| New device: networks marked Private | **This is my own network**, a setting for the network in use, as Linux has no such mark |
| Popup beside the clock | GNOME's tray opens a menu on a click, so the menu has **Quick look**. On Wayland the desktop places the popup |
| Closing keeps Sluice in the tray | The same where there is a tray. Without one, closing quits, so that Sluice never runs unseen |
| Map lines start at the Windows region | The country of the time zone, from the system's own table |
| Set up, Repair and Uninstall in the app | The package does this. The app has Start and Stop |

**Needed:** kernel 5.15 with BTF, and cgroup v2. Ubuntu 22.04, Debian 12 and current Fedora have both.

## Phases

1. Capture. 2. The service. 3. The app and the first `.deb`. 4. The desktop: icons, tray, notifications, map. 5. Blocking, after a test of the rate limiter. 6. Upload caps. 7. Ping, Wi-Fi, devices, services, packages and settings alerts. 8. `.rpm`, release and documentation.

From phase 1 on, CI attaches a build that can be tried on a Linux PC.

## Capture

eBPF programs hook the kernel functions that programs call to send and receive (fentry and fexit). They run in the calling process, so each byte comes with its PID.

| Traffic | Hook | Counted |
|---|---|---|
| TCP sent | `tcp_sendmsg`, and `tcp_sendpage` on kernels before 6.5 | What the call accepted |
| TCP received | `tcp_cleanup_rbuf` | How far the socket's read position moved. The kernel may call this several times for one read, and also when a program only peeks |
| UDP sent | `udp_sendmsg` and `udpv6_sendmsg` | What the call accepted |
| UDP received | `skb_consume_udp`, which still has the packet and so the sender | The packet's payload |

- Bytes are payload, as ETW counts them on Windows. Loopback is left out, and so is TCP from this PC to its own address.
- Counters only grow. The service reads them once a second and takes the difference, so nothing is lost between reading and resetting. Those idle for a minute are deleted.
- Flows and processes have maps of their own. A full flow map costs detail, never an app's total, and is reported through the existing `untracked` count.
- The first traffic of a process is announced at once, so that its path is read before a short-lived program is gone.
- DNS answers (UDP from port 53) are copied out for host names, by a program on the root cgroup that lets every packet pass. It can read a packet wherever the network driver has put it, which the hooks cannot. The process that asked is remembered by its socket. Where programs reach systemd-resolved in another way, the resolver's own lookups give the name.
- Each hook attaches on its own. TCP must work, or the service stops. Anything else that is missing is logged.

**Apps** are executable paths:

- without the ` (deleted)` that an update leaves behind
- through `current` for Snap and Flatpak, so that an update is not a new app
- the AppImage file itself for an AppImage, whose own path changes at every start
- System for kernel threads

Names come from the system's `.desktop` files, and are the file's name when there is none or several disagree. Those in home folders are not read: the service would show a name that any program can choose. A program that an interpreter runs shows as the interpreter, as on Windows.

**Connections** come from `/proc/net`. The process behind a socket is found by its inode in `/proc/*/fd`, which is searched only when a new inode turns up, and at most every two seconds. Sockets inside containers show while they have traffic.

**Not seen:** traffic that the kernel makes itself (a WireGuard tunnel's own packets, network drives), and MPTCP.

## Service

- systemd starts `sluiced service` as root with only the capabilities it needs. It logs to the journal and reports when it is ready.
- History is in `/var/lib/sluice`, which only root can open.
- The socket `/run/sluice/sluiced.sock` may be used by every local user, the rule Windows has too. Its folder belongs to root, and clients check that the service runs as root. On a shared PC other local accounts can therefore see which hosts are contacted.
- A second `sluiced` refuses to start.

## Approaches

| Choice | Options | Picked |
|---|---|---|
| Counting traffic | Hooks in the calling process. Programs on the root cgroup see packets, but receive them outside the process, so sockets must be mapped to processes, also those open before the start. `sock_diag` polling needs no eBPF but gives no UDP bytes, so no QUIC. pcap with `/proc` (nethogs) copies packets and misses short connections | Hooks |
| Fallback without eBPF | A second capture path to write and test, for kernels that the app's own window does not run on | None |
| Writing the kernel part | C built with clang, which adjusts to each kernel's structures when it is loaded. Rust with `aya-ebpf` needs a nightly toolchain and fixes the offsets at build time | C, loaded from Rust with `aya` |
| Blocking | nftables needs a cgroup per app, so programs would have to be moved out of the ones systemd gave them, and it shares tables with the user's firewall. eBPF on the root cgroup matches the program file | eBPF |
| Upload caps | A limiter in eBPF leaves the network settings alone. `tc` with HTB, or the `fq` scheduler, is more exact but replaces the scheduler of every network card | eBPF if it holds within 10%, else ask the user |
| Access to the socket | A `sluice` group is stricter, but takes a manual step and a new sign-in before the app works | Every local user |

## Testing

- What only reads text or bytes builds on every system, so its tests run on Windows too.
- CI sends known amounts over TCP and UDP, IPv4 and IPv6, between two network namespaces. They must match within 1% and belong to the right process.
- Later phases add blocks, lockdown, caps within 10%, and install, upgrade and removal of the packages.
- By hand on an Ubuntu or Debian PC with GNOME *(user decision)*: naming of real programs, accuracy, the footprint, the window, tray and prompts. Fedora and KDE are not checked by hand.

## Left to the builder

The exact capabilities and systemd sandbox, map sizes, and the design of phases 5 to 7 in detail, which gets a section here when they start.
