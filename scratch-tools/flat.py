#!/usr/bin/env python3
"""flat.py <sample> <root substring> [top]: where the processor was under the root frame, by function, in parts of 100 of the root."""
import re,sys,collections
exec(open(__import__('os').path.join(__import__('os').path.dirname(__file__), 'tree2.py')).read().split("best=max")[0].replace("want=sys.argv[2]; MIN=int(sys.argv[3]) if len(sys.argv)>3 else 60; DEPTH=int(sys.argv[4]) if len(sys.argv)>4 else 7",""))
want=sys.argv[2]; TOP=int(sys.argv[3]) if len(sys.argv)>3 else 40
best=max((r for r in rows if want in r[2]), key=lambda r:r[1])
i=rows.index(best); base=best[0]
sub=[rows[i]]; j=i+1
while j<len(rows) and rows[j][0]>base: sub.append(rows[j]); j+=1
self_=collections.Counter()
for k,(d,n,s) in enumerate(sub):
    kids=0; m=k+1
    while m<len(sub) and sub[m][0]>d:
        if sub[m][0]==d+2: kids+=sub[m][1]
        m+=1
    own=n-kids
    if own>0: self_[short(s)]+=own
tot=best[1]
print('root',tot,short(best[2]))
for name,n in self_.most_common(TOP): print(f'{100*n/tot:5.1f} {n:5d} {name}')
