#!/usr/bin/env python3
"""counted-read.py <ab log>: write calls of the data file a journal record, by side and by row, from the lines a
counting side prints every 500 records. A row's lines are those printed between the row before's result and its own."""
import sys, re, collections
lines = open(sys.argv[1]).read().split('\n')
pids = lines[0].split()[1:]
names = {pid: chr(ord('a') + n) for n, pid in enumerate(pids)}
phase = 'load'
rows = ['step', 'app', 'appended', 'after']
seen = collections.defaultdict(list)          # (side, phase) -> [(records, calls, bytes)]
for line in lines[1:]:
    if line.startswith('rows begin'):
        phase = rows[0]
    m = re.match(r'^(step|app|appended) [a-z]/[a-z]:', line)
    if m and phase == m.group(1):
        phase = rows[rows.index(phase) + 1]
    m = re.match(r'^counted (\d+) records (\d+) calls (\d+) bytes (\d+)', line)
    if m:
        seen[(names[m.group(1)], phase)].append(tuple(int(x) for x in m.groups()[1:]))
for (side, phase), got in sorted(seen.items()):
    if len(got) < 2:
        print(f'{side} {phase}: {len(got)} lines'); continue
    def over(a, b):
        r, c, y = (b[0] - a[0]), (b[1] - a[1]), (b[2] - a[2])
        return f'{c / r:6.1f} calls a record, {y / r / 4096:6.1f} pages of 4 KiB, {y / max(c,1) / 4096:5.1f} a call'
    n = len(got)
    print(f'{side} {phase} ({got[-1][0] - got[0][0]} records): all {over(got[0], got[-1])}')
    print(f'    first tenth {over(got[0], got[max(1, n // 10)])}; last tenth {over(got[n - 1 - max(1, n // 10)], got[-1])}')
