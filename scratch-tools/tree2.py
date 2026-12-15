#!/usr/bin/env python3
"""tree2.py <sample> <frame substring> [min] [depth]: the call tree under the frame with the most samples whose name has the substring."""
import re,sys
f=open(sys.argv[1]).read().split('\n')
want=sys.argv[2]; MIN=int(sys.argv[3]) if len(sys.argv)>3 else 60; DEPTH=int(sys.argv[4]) if len(sys.argv)>4 else 7
top=f.index(next(l for l in f if 'Sort by top of stack' in l))
start=next(i for i,l in enumerate(f) if l.startswith('Call graph:'))
CR={'hardwood','hardwood_kernel','hardwood_sys','hardwood_format','hardwood_measure','alloc','core','std'}
def short(s):
    s=re.sub(r'\s+\(in .*','',s)
    if not s.startswith('_R'): return s[:50]
    s=re.sub(r'Cs[0-9a-zA-Z]*?_','',s); out=[]; i=0
    while i<len(s):
        if s[i].isdigit():
            j=i
            while j<len(s) and s[j].isdigit(): j+=1
            n=int(s[i:j]); k=j+1 if j<len(s) and s[j]=='_' else j
            t=s[k:k+n]
            if n>=2 and len(t)==n and re.fullmatch(r'[A-Za-z_][A-Za-z_0-9]*',t):
                out.append(t); i=k+n; continue
            i=j
        else: i+=1
    out=[x for x in out if x not in CR and x not in ('Db','Handle','Store','Hold','tree','kernel')]
    return '::'.join(out[-3:])[:60]
rows=[]
for l in f[start+1:top]:
    m=re.match(r'^([ +!:|]*?)(\d+) (.+)$',l)
    if m: rows.append((len(m.group(1)),int(m.group(2)),m.group(3)))
best=max((r for r in rows if want in r[2]), key=lambda r:r[1])
i=rows.index(best); base=best[0]
print('root',best[1],short(best[2]))
j=i+1
while j<len(rows) and rows[j][0]>base:
    d,n,s=rows[j]; lvl=(d-base)//2
    if n>=MIN and lvl<=DEPTH: print(f"{'  '*lvl}{n:5d} {short(s)}")
    j+=1
