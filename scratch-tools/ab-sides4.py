#!/usr/bin/env python3
"""ab-sides3.py <out.json> <binary>... -- <row:blocks:per-block>...

Any number of builds of the paired side, loaded at once and timed by turns: each block of a row is run by every side,
in an order that puts each side in each place as often as any other. Kept for each block of each side: the time of each thing, and the
instructions retired and the processor's cycles the side ran in it (proc_pid_rusage). Each side is read against the
one before it.
"""
import os, json, math, selectors, statistics, subprocess, sys, tempfile, shutil, time
from rusage import ran

out = sys.argv[1]
cut = sys.argv.index('--')
binaries, specs = sys.argv[2:cut], [s.split(':') for s in sys.argv[cut + 1:]]
names = [chr(ord('a') + n) for n in range(len(binaries))]
root = tempfile.mkdtemp(prefix='ab.', dir=os.environ.get('AB_DIR', '.'))

small = ['small'] if os.environ.get('AB_SMALL') else []
sides = [subprocess.Popen([binary, 'paired-side', f'{root}/{name}', *small], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True, bufsize=1) for name, binary in zip(names, binaries)]
began = time.time()
print('sides', ' '.join(str(side.pid) for side in sides), flush=True)

waiting = selectors.DefaultSelector()
for which, side in enumerate(sides):
    waiting.register(side.stdout, selectors.EVENT_READ, which)
loads = [None] * len(sides)
while any(load is None for load in loads):
    for key, _ in waiting.select():
        which = key.data
        took = dict(ran(sides[which].pid), clock=time.time() - began)
        line = sides[which].stdout.readline()
        assert line.startswith('loaded'), line
        loads[which] = took
        waiting.unregister(sides[which].stdout)
for which, load in enumerate(loads):
    print(f'loaded {names[which]}: {load["clock"]:.0f} s by the clock, {load["instructions"]/1e9:.1f} G instructions, '
          f'{load["cycles"]/1e9:.1f} G cycles', flush=True)

# Rows begin only once the file named by AB_GO is there, if one is named: whatever else was run while the sides
# loaded is over by then.

go = os.environ.get('AB_GO')
while go and not os.path.exists(go):
    time.sleep(1)
print(f'rows begin {time.time() - began:.0f} s in', flush=True)

def do(side, row, count):
    before = ran(side.pid)
    times = []
    for _ in range(count):
        side.stdin.write(row + '\n'); side.stdin.flush()
        times.append(int(side.stdout.readline().split()[0]))
    after = ran(side.pid)
    return times, after['instructions'] - before['instructions'], after['cycles'] - before['cycles']

def rest(side):
    side.stdin.write('rest\n'); side.stdin.flush()
    assert side.stdout.readline().startswith('rested')

def said(row, per, kept, one, other):
    x, y = kept[one], kept[other]
    flat = [[t for times, _, _ in side for t in times] for side in (x, y)]
    whole = [statistics.median(f) for f in flat]
    logs = [math.log(q / p) for p, q in zip(*flat)]
    blocks = sorted(statistics.median(q[0]) / statistics.median(p[0]) for p, q in zip(x, y))
    n = len(blocks)
    line = (f'{row} {names[other]}/{names[one]}: medians {whole[0]/1000:.1f} and {whole[1]/1000:.1f} us, '
            f'{whole[1]/whole[0]:.4f}; by pair {math.exp(statistics.mean(logs)):.4f} give or take '
            f'{2 * statistics.stdev(logs) / math.sqrt(len(logs)):.4f}; by block {statistics.median(blocks):.4f} '
            f'({blocks[n//4]:.4f} to {blocks[(3*n)//4]:.4f}, {n} of {per})')
    sums = [[sum(times) for times, _, _ in side] for side in (x, y)]
    each = sorted(q / p for p, q in zip(*sums))
    line += (f'; blocks whole: medians {statistics.median(sums[0])/1e6:.2f} and {statistics.median(sums[1])/1e6:.2f} ms, '
             f'{statistics.median(sums[1])/statistics.median(sums[0]):.4f}, block against block {statistics.median(each):.4f}'
             f' ({each[n//4]:.4f} to {each[(3*n)//4]:.4f}), all {sum(sums[1])/sum(sums[0]):.4f}')
    for what, at in (('instructions', 1), ('cycles', 2)):
        p, q = sum(b[at] for b in x), sum(b[at] for b in y)
        per_block = sorted(b[at] / a[at] for a, b in zip(x, y))
        line += (f'; {what} {q/p:.4f}, block against block {statistics.median(per_block):.4f} '
                 f'({per_block[n//4]:.4f} to {per_block[(3*n)//4]:.4f})')
    print(line, flush=True)

result = {'binaries': binaries, 'loads': loads}
def order(block):
    """Each side in each place as often as any other, every round of as many blocks as there are sides: the sides
    in a ring begun one further on at each block, and the ring the other way round in every other round."""
    n = len(sides)
    ring = [(block + k) % n for k in range(n)]
    return ring[::-1] if (block // n) % 2 else ring

for row, blocks, per in specs:
    blocks, per = int(blocks), int(per)
    for side in sides:
        do(side, row, int(os.environ.get('AB_WARM', '240'))); rest(side)
    kept = [[] for _ in sides]
    for block in range(blocks):
        for which in order(block):
            kept[which].append(do(sides[which], row, per))
    for one in range(len(sides) - 1):
        said(row, per, kept, one, one + 1)
    if len(sides) > 2:
        said(row, per, kept, 0, len(sides) - 1)
    result[row] = kept
    json.dump(result, open(out, 'w'))
    for side in sides:
        rest(side)
for side in sides:
    side.stdin.close(); side.wait()
shutil.rmtree(root, ignore_errors=True)
print(f'done in {time.time() - began:.0f} s')
