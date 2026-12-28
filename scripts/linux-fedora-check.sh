#!/usr/bin/env bash
# Runs linux-package-check.sh on Fedora: in a container that systemd runs, as
# an ordinary user who may use sudo. The kernel is that of the machine.
# Usage: scripts/linux-fedora-check.sh <file.rpm> <the app's test program>
set -euo pipefail

work=$(mktemp -d)
trap 'docker rm -f sluice-fedora > /dev/null 2>&1 || true; rm -rf "$work"' EXIT
# For the ordinary user in there as well.
chmod 755 "$work"
cp "$1" "$work/sluice.rpm"
install -m 755 "$2" "$work/app-tests"
cp scripts/linux-package-check.sh "$work/"
docker build -t sluice-fedora - <<'DOCKER'
FROM fedora:latest
RUN dnf install -y --setopt=install_weak_deps=False \
      systemd sudo polkit dbus-daemon procps-ng which \
      xorg-x11-server-Xvfb xorg-x11-xauth dejavu-sans-fonts \
  && dnf clean all \
  && useradd tester \
  && echo 'tester ALL=(ALL) NOPASSWD: ALL' > /etc/sudoers.d/tester
CMD ["/sbin/init"]
DOCKER
docker run -d --name sluice-fedora --privileged --tmpfs /run --tmpfs /tmp \
  -v "$work:/work:ro" sluice-fedora

for _ in $(seq 30); do
  state=$(docker exec sluice-fedora systemctl is-system-running 2> /dev/null || true)
  case $state in running | degraded) break ;; esac
  sleep 1
done
# Limits are kept there. systemd mounts it on a PC, but not in a container.
docker exec sluice-fedora sh -c 'mountpoint -q /sys/fs/bpf || mount -t bpf -o mode=0700 bpf /sys/fs/bpf'
echo "Fedora: $(docker exec sluice-fedora cat /etc/fedora-release), $state"

docker exec -u tester -w /home/tester sluice-fedora /work/linux-package-check.sh /work/sluice.rpm
# The libraries came with the package and stay, as other packages may.
docker exec -u tester sluice-fedora /work/app-tests package:: --nocapture
