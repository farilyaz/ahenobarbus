#!/bin/bash
# Three jobs of one agent that together want a third more memory than there is. Without help
# Linux kills one of them. Used by tests/linux.sh.
cat >"$1/eat.py" <<'P'
import sys, time
name = sys.argv[1]
free = next(int(l.split()[1]) for l in open("/proc/meminfo") if l.startswith("MemAvailable")) * 1024
free = int(sys.argv[2]) if len(sys.argv) > 2 else free
want, held, start = int(free * 0.45), [], time.time()
step = want // 60
while sum(map(len, held)) < want:
    held.append(bytearray(b"x") * step)
    time.sleep(0.4)
time.sleep(4)
print(f"job {name} ended well after {time.time() - start:.0f} s, {want >> 20} MB", flush=True)
P
free=$(($(awk '/^MemAvailable/ { print $2 }' /proc/meminfo) * 1024))
jobs=()
for n in 1 2 3; do
    python3 "$1/eat.py" $n $free & jobs+=($!)
    sleep 1
done
bad=0
for j in "${jobs[@]}"; do wait "$j" || { echo "a job was killed: $?"; bad=1; }; done
exit $bad
