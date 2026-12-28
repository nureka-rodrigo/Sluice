#!/usr/bin/env bash
# Runs sluiced as the systemd service it is installed as, and checks what a
# user would notice. For CI: it installs to /usr/bin and removes that again.
# Usage: scripts/linux-service-check.sh <folder with sluiced and sluice>
set -euo pipefail

built=$1
unit=/etc/systemd/system/sluiced.service
for path in /usr/bin/sluiced /usr/bin/sluice "$unit" /var/lib/sluice; do
  if sudo test -e "$path"; then
    echo "$path is there already. This is only for a machine without Sluice." >&2
    exit 1
  fi
done

fail() {
  echo "FAILED: $1" >&2
  sudo journalctl -u sluiced --no-pager -n 50 >&2 || true
  exit 1
}
clean_up() {
  sudo systemctl stop sluiced 2>/dev/null || true
  sudo rm -rf /usr/bin/sluiced /usr/bin/sluice "$unit" /var/lib/sluice /run/sluice /sys/fs/bpf/sluice
  sudo systemctl daemon-reload
}
state_is() {
  local state
  state=$(sluiced status)
  [ "$state" = "$1" ] || fail "the state is $state, not $1"
}
online() { "$@" https://github.com > /dev/null 2>&1; }
fetch=(curl -s -m 5 -o /dev/null)
other=(wget -q -T 5 -t 1 -O /dev/null)
trap clean_up EXIT

sudo install -m 755 "$built/sluiced" "$built/sluice" /usr/bin/
state_is not_installed
sudo install -m 644 packaging/linux/sluiced.service "$unit"
sudo systemctl daemon-reload
systemd-analyze verify "$unit"
state_is stopped

sudo sluiced start || fail "it does not start"
state_is running

# From here on as an ordinary user, like the app.
for _ in $(seq 20); do curl -s -o /dev/null https://github.com || true; sleep 0.3; done &
timeout 8 sluice top --json > top.json || true
wait
grep -q '"/usr/bin/curl"' top.json || { tail -n 1 top.json >&2; fail "curl was not counted"; }
sluice history --json > /dev/null || fail "there is no history"

warnings=$(sudo journalctl -u sluiced -o cat --no-pager | grep -E '^ *(WARN|ERROR)' || true)
[ -z "$warnings" ] || fail "it warns: $warnings"
[ "$(sudo stat -c '%a %U' /var/lib/sluice)" = "700 root" ] || fail "others can read the data folder"

online "${fetch[@]}" && online "${other[@]}" || fail "this machine is not online"
sudo sluiced limit block /usr/bin/curl
if online "${fetch[@]}"; then fail "a blocked program is online"; fi
online "${other[@]}" || fail "a block cuts off another program"
sudo sluiced limit lockdown on
if online "${other[@]}"; then fail "a program is online while everything is cut off"; fi
sudo sluiced stop
if online "${other[@]}"; then fail "stopping the service lifts a lockdown"; fi
[ -e /run/sluice/lockdown ] || fail "the app cannot tell that everything is cut off"
sudo sluiced limit lockdown off
[ ! -e /run/sluice/lockdown ] || fail "the app would still say that everything is cut off"
online "${other[@]}" || fail "a lockdown cannot be lifted without the service"
if online "${fetch[@]}"; then fail "stopping the service lifts a block"; fi
sudo sluiced start
online "${other[@]}" || fail "starting the service cuts everything off again"
if online "${fetch[@]}"; then fail "starting the service lifts a block"; fi
sudo sluiced limit cap /usr/bin/curl 125000
sudo sluiced limit unblock /usr/bin/curl
online "${fetch[@]}" || fail "a cap cuts a program off"
sudo sluiced limit uncap /usr/bin/curl
online "${fetch[@]}" || fail "a block cannot be lifted"
if sudo test -e /sys/fs/bpf/sluice; then fail "something stays loaded without a limit"; fi

if second=$(sudo sluiced 2>&1); then fail "a second one starts"; fi
grep -q 'already in use' <<< "$second" || fail "a second one says: $second"
timeout 3 sluice top --json > top.json || true
[ -s top.json ] || fail "the first one stopped answering"

sudo sluiced stop
state_is stopped
if sluice top --json > /dev/null 2> gone.txt; then fail "it still answers"; fi
grep -q 'not running' gone.txt || fail "without the service, sluice says: $(cat gone.txt)"
sudo test -s /var/lib/sluice/history.db || fail "no history was kept"
rm -f top.json gone.txt
echo "The service works."
