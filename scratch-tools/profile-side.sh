#!/bin/bash
# profile-side.sh <binary> <row> <things> <out-prefix>
# Starts one paired side of <binary>, waits until it has loaded, has it do <things> of <row> while it is sampled,
# and writes the sample's call tree to <out-prefix>.sample and the things' times to <out-prefix>.times.
set -u
bin=$1; row=$2; things=$3; out=$4
dir=$(mktemp -d "${TMPDIR:-/tmp}/side.XXXXXX")
fifo=$dir/in
mkfifo "$fifo"
"$bin" paired-side "$dir/db" < "$fifo" > "$out.times" &
pid=$!
exec 3> "$fifo"
# Wait for the load.
while ! grep -q '^loaded' "$out.times" 2>/dev/null; do
  kill -0 $pid 2>/dev/null || { echo "side died"; exit 1; }
  sleep 1
done
echo "loaded, pid $pid"
# A round not sampled, then at rest.
for _ in $(seq 1 240); do echo "$row" >&3; done
echo rest >&3
while ! grep -q '^rested' "$out.times"; do sleep 0.2; done
# Sampled.
sample $pid 600 1 -mayDie -file "$out.sample" > /dev/null 2>&1 3>&- &
sampler=$!
sleep 1
for _ in $(seq 1 "$things"); do echo "$row" >&3; done
exec 3>&-
wait $pid
kill -INT $sampler 2>/dev/null
wait $sampler 2>/dev/null
rm -rf "$dir"
echo "done: $(grep -c '^[0-9]' "$out.times") things"
