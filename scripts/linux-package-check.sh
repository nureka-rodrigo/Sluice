#!/usr/bin/env bash
# Installs the .deb, checks what a user gets, updates it and removes it again.
# For CI: it changes the system it runs on.
# Usage: scripts/linux-package-check.sh <file.deb>
set -euo pipefail

deb=$(realpath "$1")
if dpkg -s sluice > /dev/null 2>&1 || sudo test -e /var/lib/sluice; then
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

dpkg-deb --info "$deb"
dpkg-deb --contents "$deb"

sudo apt-get install -y "$deb"
state_is running "after installing"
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
sudo dpkg -i "$deb"
state_is running "after an update"
[ "$pid" != "$(systemctl show sluiced --property=MainPID --value)" ] || fail "the old service still runs after an update"
answers "after an update"

sudo sluiced stop
sudo dpkg -i "$deb"
state_is stopped "after an update while it was stopped"

sudo sluiced start
sudo sluiced limit block /usr/bin/curl
if curl -s -m 5 -o /dev/null https://github.com; then fail "a blocked program is online"; fi
sudo apt-get remove -y sluice
curl -s -m 10 -o /dev/null https://github.com || fail "removing leaves a program blocked"
[ ! -e /usr/bin/sluiced ] || fail "removing leaves the service's program"
if systemctl is-active --quiet sluiced; then fail "removing leaves the service running"; fi
sudo test -s /var/lib/sluice/history.db || fail "removing deletes the history"
sudo apt-get purge -y sluice
if sudo test -e /var/lib/sluice; then fail "purging keeps the history"; fi
rm -f answer.json "$log"
echo "The package works."
