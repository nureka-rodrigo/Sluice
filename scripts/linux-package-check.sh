#!/usr/bin/env bash
# Installs the .deb or the .rpm, checks what a user gets, updates it and removes it again.
# For CI: it changes the system it runs on.
# Usage: scripts/linux-package-check.sh <file.deb or file.rpm>
set -euo pipefail

package=$(realpath "$1")
case $package in
  *.deb)
    show() { dpkg-deb --info "$package" && dpkg-deb --contents "$package"; }
    install_it() { sudo apt-get install -y "$package"; }
    update_it() { sudo dpkg -i "$package"; }
    remove_it() { sudo apt-get remove -y sluice; }
    ;;
  *.rpm)
    show() { rpm -qip --requires --scripts "$package" && rpm -qlp "$package"; }
    install_it() { sudo dnf install -y "$package"; }
    update_it() { sudo dnf reinstall -y "$package"; }
    # Not what came with it, which linux-fedora-check.sh needs afterwards.
    remove_it() { sudo dnf remove -y --setopt=clean_requirements_on_remove=False sluice; }
    ;;
  *)
    echo "$package is neither a .deb nor a .rpm." >&2
    exit 1
    ;;
esac
if [ -e /usr/bin/sluiced ] || sudo test -e /var/lib/sluice; then
  echo "Sluice is on this machine already. This is only for one without it." >&2
  exit 1
fi

fail() {
  echo "FAILED: $1" >&2
  sudo journalctl -u sluiced --no-pager -n 50 >&2 || true
  exit 1
}
state_is() {
  local state
  state=$(sluiced status)
  [ "$state" = "$1" ] || fail "$2: the service is $state, not $1"
}
answers() {
  timeout 3 sluice top --json > answer.json || true
  [ -s answer.json ] || fail "$1: the service does not answer an ordinary user"
}

show
install_it
state_is running "after installing"
[ -s /usr/share/doc/sluice/copyright ] || [ -s /usr/share/licenses/sluice/LICENSE ] || fail "the licence is missing"
answers "after installing"
[ "$(systemctl is-enabled sluiced)" = enabled ] || fail "it would not start with the PC"
pkaction --action-id io.github.nureka-rodrigo.sluice.change --verbose | grep -q '/usr/bin/sluiced' ||
  fail "the password prompt is not set up"
grep -rlq '^Exec=sluice-app' /usr/share/applications || fail "it is not in the menu"

# The window needs a screen. It has to come up and stay.
log=$(mktemp)
timeout 15 xvfb-run -a dbus-run-session -- sluice-app > "$log" 2>&1 && code=0 || code=$?
cat "$log"
[ "$code" = 124 ] || fail "the app ended by itself with code $code"
if grep -q panicked "$log"; then fail "the app panicked"; fi

pid=$(systemctl show sluiced --property=MainPID --value)
update_it
state_is running "after an update"
[ "$pid" != "$(systemctl show sluiced --property=MainPID --value)" ] || fail "the old service still runs after an update"
answers "after an update"

sudo sluiced stop
update_it
state_is stopped "after an update while it was stopped"

sudo sluiced start
sudo sluiced limit block /usr/bin/curl || fail "nothing can be blocked"
if curl -s -m 5 -o /dev/null https://github.com; then fail "a blocked program is online"; fi
remove_it
curl -s -m 10 -o /dev/null https://github.com || fail "removing leaves a program blocked"
[ ! -e /usr/bin/sluiced ] || fail "removing leaves the service's program"
if systemctl is-active --quiet sluiced; then fail "removing leaves the service running"; fi
sudo test -s /var/lib/sluice/history.db || fail "removing deletes the history"
# Only Debian's packages can be purged.
if [[ $package = *.deb ]]; then
  sudo apt-get purge -y sluice
  if sudo test -e /var/lib/sluice; then fail "purging keeps the history"; fi
fi
rm -f answer.json "$log"
echo "The package works."
