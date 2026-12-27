# Linux monitoring design

Date: 2026-12-27. Scope, packages and test machine are user decisions. The rest was approved with the plan on the same day.

## Intent

People on Linux see which app uses their connection, live and over time, as people on Windows do. The exit criterion is the one of the v1 design: parity with Windows monitoring.

**In the first release:** live rates per app, connections with host names, history, new-app, unusual-upload, DNS and hosts alerts, the weekly summary, the data plan, a tray icon, `sluice top` and `sluice history`, and `.deb` and `.rpm` packages that install the service.

**Non-goals for now:** blocking, caps, lockdown, schedules, quotas and profiles. Ping, the look-alike Wi-Fi warning, the new-device alert, publisher signatures and list downloads. The tray popup, AppImage, ARM64 and systems without systemd.

**Anti-goals:** showing something that does not work on Linux. What is missing is hidden, on every screen and in Find. A service that guesses: if traffic cannot be measured, it says why and stops.

## Capture

eBPF programs hook the kernel functions that programs call to send and receive (fentry and fexit). They run in the calling process, so each byte comes with its PID.

| Traffic | Hook |
|---|---|
| TCP sent | the TCP send function |
| TCP received | `tcp_cleanup_rbuf` |
| UDP sent | the UDP send functions for IPv4 and IPv6 |
| UDP received | `skb_consume_udp`, which still has the packet and so the sender |

- Bytes are payload, as ETW counts them on Windows. Loopback is left out.
- Counters only grow. The service reads them once a second and takes the difference, so nothing is lost between reading and resetting. Idle ones are deleted.
- Flows and processes have maps of their own. A full flow map costs detail, never an app's total, and is reported through the existing `untracked` count.
- The first traffic of a process is announced at once, so that its path is read before a short-lived program is gone.
- DNS answers (UDP from port 53) are copied out for host names. An app that asks the local resolver at 127.0.0.53 is known by its PID. Where programs ask systemd-resolved in another way, the resolver's own lookups give the name.
- Each hook attaches on its own. Without the UDP ones there is a warning and TCP still counts.

The kernel must be 5.8 or newer with BTF. Everything Tauri 2 runs on (Ubuntu 22.04, Debian 12 and newer) is.

**Apps** are executable paths, without the ` (deleted)` that an update leaves behind. Kernel threads are System. Names come from `.desktop` files, and are the file's name when there is none or several disagree. A program that an interpreter runs shows as the interpreter, as on Windows.

**Connections** come from `/proc/net`. The process behind a socket is found by its inode in `/proc/*/fd`, which is searched only when a new inode turns up, and not more often than the footprint budget allows. Sockets inside containers show while they have traffic.

## Service

- systemd starts `sluiced service` as root with only the capabilities it needs. It logs to the journal and reports when it is ready.
- History is in `/var/lib/sluice`, which only root can open.
- The socket `/run/sluice/sluiced.sock` may be used by every local user, the rule Windows has too. Its folder belongs to root, and clients check that the service runs as root. On a shared PC other local accounts can therefore see which hosts are contacted.
- A second `sluiced` refuses to start.

## App

- Start and Stop go to systemd over D-Bus, and the desktop asks for the password. Installing and removing the service is the package's job, so there is no Set up, Repair or Uninstall.
- A click on the tray icon opens the window. On a desktop without tray icons, closing the window quits, so that Sluice never runs unseen.

## Approaches

| Choice | Options | Picked |
|---|---|---|
| Counting traffic | Hooks in the calling process. Programs on the root cgroup see packets, but receive them outside the process, so sockets must be mapped to processes, also those open before the start. `sock_diag` polling needs no eBPF but gives no UDP bytes, so no QUIC. pcap with `/proc` (nethogs) copies packets and misses short connections | Hooks |
| Fallback without eBPF | A second capture path to write and test, for kernels that the app's own window does not run on | None |
| Writing the kernel part | C built with clang, which adjusts to each kernel's structures when it is loaded. Rust with `aya-ebpf` needs a nightly toolchain and fixes the offsets at build time | C, loaded from Rust with `aya` |
| Access to the socket | A `sluice` group is stricter, but takes a manual step and a new sign-in before the app works | Every local user |

## Testing

- CI sends known amounts over TCP and UDP, IPv4 and IPv6, between two network namespaces. They must match within 1% and belong to the right process.
- CI installs, upgrades and removes the package and looks for the service and the socket.
- By hand on a Linux PC: accuracy against interface counters, QUIC, Flatpak, containers and a VPN, the footprint, GNOME and KDE on Wayland and X11.

## Left to the builder

The exact capabilities and systemd sandbox, map sizes, and how often `/proc` is searched.
