#!/bin/sh
# Installs the packed program like a person does, and lets the real systemd service work.
# Only for a computer that nobody uses, such as those of GitHub.
# usage: tests/linux.sh <folder with the packed files> [memory]
set -eu
[ -n "${CI:-}" ] || { echo "this turns on the real service. Only for CI." >&2; exit 2; }
from=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")/.." && pwd)
temp=$(mktemp -d)
say() { echo "--- $1"; }
fail() {
    echo "FAILED: $1" >&2
    systemctl --user status aheno --no-pager >&2 || true
    journalctl --user -u aheno --no-pager -n 40 >&2 || true
    tail -n 30 "$HOME/.aheno/history.log" >&2 || true
    exit 1
}
until_ok() { # what, command
    what=$1 n=0; shift
    until "$@" >/dev/null 2>&1; do
        n=$((n + 1)); [ $n -lt "${tries:-300}" ] || fail "$what"
        sleep 0.2
    done
    echo "ok: $what"
}

# The runner has no login, so its service manager has to be started.
sudo loginctl enable-linger "$(id -un)"
XDG_RUNTIME_DIR="/run/user/$(id -u)"; export XDG_RUNTIME_DIR
until_ok "systemd of the user answers" systemctl --user show-environment

say "install"
AHENO_FROM="file://$from" SHELL=/bin/bash sh "$here/install.sh" </dev/null | tee "$temp/said"
grep -q "aheno setup" "$temp/said" || fail "it should say what comes next"
PATH="$HOME/.local/bin:$PATH"; export PATH
mkdir -p "$HOME/.claude"

say "turn it on, as a person in a terminal"
echo y | script -qec "aheno setup" /dev/null | cat
until_ok "the service runs" systemctl --user is-active aheno
aheno status
grep -q "aheno" "$HOME/.claude/settings.json" || fail "Claude Code is not connected"
# An agent may not turn it on, and there is no screen to ask on.
! aheno install </dev/null 2>"$temp/said" || fail "nobody agreed"
grep -q "a person has to decide" "$temp/said" || fail "it should say who decides"

say "made-up readings, real service and real jobs"
mkdir -p "$HOME/.config/systemd/user/aheno.service.d"
echo "1 80 0 0 20 99999 10 0 999" >"$temp/vitals"
printf '[Service]\nEnvironment=AHENO_TEST_VITALS=%s\n' "$temp/vitals" >"$HOME/.config/systemd/user/aheno.service.d/test.conf"
systemctl --user daemon-reload && systemctl --user restart aheno
# An agent with two jobs that keep a core busy each, below a shell.
cp /bin/bash "$temp/claude"
cat >"$temp/agent.sh" <<'A'
yes >/dev/null & echo $! >"$1/one"
sleep 2
# Only a big one is worth pausing when memory is short.
python3 -c 'x = b"x" * (900 << 20)
while True: pass' & echo $! >"$1/two"
wait
A
# The agent starts its commands through a shell, as they all do.
"$temp/claude" -c "bash '$temp/agent.sh' '$temp'; :" &
agent=$!
trap 'kill $agent $(cat "$temp/one" "$temp/two") 2>/dev/null || true' EXIT
until_ok "both jobs run" test -s "$temp/two"
one=$(cat "$temp/one") two=$(cat "$temp/two")
cores() { taskset -cp "$1" | sed 's/.*: //'; }
all=$(cores 1)
state() { sed 's/.*) //; s/ .*//' "/proc/$1/stat"; }
slowed() { [ "$(cores "$1")" != "$all" ]; }
both_slowed() { slowed "$one" && slowed "$two"; }
both_fast() { ! slowed "$one" && ! slowed "$two"; }
is() { [ "$(state "$1")" = "$2" ]; }
new_guard() { now=$(systemctl --user show -p MainPID --value aheno); [ "$now" -gt 0 ] && [ "$now" != "$guard" ]; }
runs() { ! is "$1" T; }
sleep 3
both_fast || fail "with nothing wrong, every job has all cores"
echo "1 80 0 2 20 99999 10 0 999" >"$temp/vitals"
until_ok "heat slows both jobs" both_slowed
echo "of cores $all they use $(cores "$one")"
aheno check || true
echo "1 80 0 0 20 99999 10 0 999" >"$temp/vitals"
# It waits for a minute after heat, and for half of one between two jobs.
tries=900
until_ok "both get all cores back" both_fast
tries=300
echo "4 5 0 0 20 99999 10 0 999" >"$temp/vitals"
until_ok "short memory pauses the newest job" is "$two" T
runs "$one" || fail "the oldest job must go on"
guard=$(systemctl --user show -p MainPID --value aheno)
kill -9 "$guard"
until_ok "a killed guard leaves nothing paused" runs "$two"
both_fast || until_ok "nor slowed" both_fast
echo "1 80 0 0 20 99999 10 0 999" >"$temp/vitals"
until_ok "systemd starts it again" new_guard
kill $agent "$one" "$two" 2>/dev/null || true
rm -r "$HOME/.config/systemd/user/aheno.service.d"
systemctl --user daemon-reload && systemctl --user restart aheno

if [ "${2:-}" = memory ]; then
    say "three jobs that want more memory than there is"
    "$temp/claude" -c "bash '$here/tests/linux-memory.sh' '$temp'; :" || fail "the jobs did not end well"
    grep -c "  paused " "$HOME/.aheno/history.log" || fail "nothing was paused"
fi

say "what it did"
aheno log | tail -n 20
ps -o %cpu=,rss=,args= -p "$(systemctl --user show -p MainPID --value aheno)"

say "turn it off"
aheno uninstall
! systemctl --user is-active aheno || fail "it still runs"
[ ! -e "$HOME/.config/systemd/user/aheno.service" ] || fail "the service is still there"
! grep -q "aheno" "$HOME/.claude/settings.json" || fail "Claude Code is still connected"
echo "everything worked"
