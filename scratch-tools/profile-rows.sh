#!/bin/bash
# profile-rows.sh <binary> <out-prefix> <row>:<things> ...
# One paired side of <binary>, loaded once; each row is done <things> times while sampled, after a round not
# sampled and a rest. Writes <out-prefix>.<row>.sample for each.
set -u
bin=$1; out=$2; shift 2
dir=$(mktemp -d "${TMPDIR:-/tmp}/side.XXXXXX")
fifo=$dir/in
mkfifo "$fifo"
"$bin" paired-side "$dir/db" < "$fifo" > "$out.times" &
pid=$!
exec 3> "$fifo"
while ! grep -q '^loaded' "$out.times" 2>/dev/null; do
  kill -0 $pid 2>/dev/null || { echo "side died"; exit 1; }
  /bin/sleep 1
done
echo "loaded, pid $pid, $(date +%H:%M:%S)"
rests=0
rest() {
  echo rest >&3
  rests=$((rests + 1))
  while [ "$(grep -c '^rested' "$out.times")" -lt "$rests" ]; do /bin/sleep 0.2; done
}
for spec in "$@"; do
  row=${spec%%:*}; things=${spec##*:}
  for _ in $(seq 1 240); do echo "$row" >&3; done
  rest
  sample $pid 600 1 -mayDie -file "$out.$row.sample" > /dev/null 2>&1 3>&- &
  sampler=$!
  /bin/sleep 1
  for _ in $(seq 1 "$things"); do echo "$row" >&3; done
  rest
  kill -INT $sampler 2>/dev/null
  wait $sampler 2>/dev/null
  echo "$row sampled, $(date +%H:%M:%S)"
done
exec 3>&-
wait $pid
rm -rf "$dir"
echo "done"
