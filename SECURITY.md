# Security policy

Sluice installs a privileged background service (`sluiced`) and, optionally, a network driver. Security reports are taken seriously.

## Reporting a vulnerability

**Do not open a public issue.** Use GitHub private vulnerability reporting:
open the repository's **Security** tab and click **Report a vulnerability**.
Only the maintainers can see the report.

Please include:
- affected version, and Windows build or Linux distribution,
- what an attacker can do (for example: local privilege escalation through the IPC pipe or socket),
- steps to reproduce or a proof of concept.

You will get an acknowledgement within 7 days. Fixes are released as a patch version and credited in the advisory unless you prefer otherwise.

## Supported versions

Before 1.0, only the latest release receives security fixes.

| Version | Supported |
|---|---|
| latest 0.x | yes |
| older | no |

## Scope

In scope: `sluiced`, its IPC endpoint (named pipe ACLs, socket checks, message validation), the installer and the Linux packages, the GUI and CLI, and release artifacts.
Out of scope: issues that need an attacker who is already an administrator on the machine.
