import json, sys, statistics as st
d = json.load(open(sys.argv[1]))
names = 'abcdefgh'
n = len(d['loads'])
for row in ('step', 'app', 'appended'):
    sides = d[row]
    print(row, '(%d blocks of %d)' % (len(sides[0]), len(sides[0][0][0])))
    whole = [st.median(sum(block[0]) for block in side) for side in sides]
    ins = [sum(block[1] for block in side) for side in sides]
    cyc = [sum(block[2] for block in side) for side in sides]
    for w in range(n):
        print('  %s: block %.2f ms, %.2f G instr, %.2f G cycles' % (names[w], whole[w] / 1e6, ins[w] / 1e9, cyc[w] / 1e9))
    for w in range(1, n):
        r_i = st.median(bn[1] / bo[1] for bn, bo in zip(sides[w], sides[w - 1]))
        r_c = st.median(bn[2] / bo[2] for bn, bo in zip(sides[w], sides[w - 1]))
        print('  %s against %s, fewer in 100: instructions %.1f (by block %.1f), cycles %.1f (by block %.1f), time by whole blocks %.1f' % (
            names[w], names[w - 1], 100 * (1 - ins[w] / ins[w - 1]), 100 * (1 - r_i), 100 * (1 - cyc[w] / cyc[w - 1]), 100 * (1 - r_c), 100 * (1 - whole[w] / whole[w - 1])))
