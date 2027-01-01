# cmp.py DIR [N]: certain answers of DIR.got against DIR.javac; a method tN or a declaration with an error is left out
import sys,re,collections as C
D=sys.argv[1]; show=int(sys.argv[2]) if len(sys.argv)>2 else 10
src={}
import os
GOT=os.environ.get('GOT',D+'.got'); JV=os.environ.get('JV',D+'.javac'); ER=JV.replace('.javac','.err')
def lines(p):
    if p not in src: src[p]=open(f'{D}/{p}').read().split('\n')
    return src[p]
def span(p,n):
    """the test method around line n, or None"""
    L=lines(p); i=n-1
    if i>=len(L): return None  # javac gives a line past the end: the whole program is left out
    while i>=0 and not re.match(r'  (static )?(<.*> )?void t\d+\(',L[i]):
        if L[i]=='  }' and i!=n-1 or i<n-1 and L[i].startswith('}'): return None
        i-=1
    if i<0: return None
    j=i
    while L[j]!='  }': j+=1
    return (i+1,j+1) if i+1<=n<=j+1 else None
bad=C.defaultdict(set); dead=set(); why=C.Counter()
for l in open(ER):
    p,n,m=l.rstrip('\n').split(' ',2); n=int(n)
    s=span(p,n) if p!='?' else None
    if s: bad[p].update(range(s[0],s[1]+1))
    else: dead.add(re.sub(r'\D','',p.split('/')[0])); why[m[:60]]+=1
def read(f):
    a=C.defaultdict(list)
    for l in open(f):
        l,t=l.rstrip('\n').split(' -> '); p,n,name=(l.split(' ',2)+[''])[:3]
        if re.sub(r'\D','',p.split('/')[0]) in dead or int(n) in bad[p]: continue
        a[p,int(n),name].append(t)
    return a
J,G=read(JV),read(GOT)
J2=C.defaultdict(list)
for (p,n,name),t in J.items(): J2[p,n].extend(t)
tot=sure=right=0; wrong=C.defaultdict(list)
for (p,n,name),ts in G.items():
    want=J.get((p,n,name)) or (J[p,n,'::']+J.get((p,n,'this'),[])+J.get((p,n,'super'),[]) if (p,n,'::') in J else J2[p,n])
    if name[:1].isupper(): want=want+J.get((p,n,'this'),[])+J.get((p,n,'super'),[])
    if (p,n,'::') in J and (p,n,name) in J: want=want+J[p,n,'::']
    for t in ts:
        tot+=1
        if t.endswith('?'): right+=t[:-1] in want; continue
        sure+=1
        if t not in want and 'skip' not in want: wrong[p,n].append((name,t,want))
progs={p.split('/')[0][1:] for p,_ in J2}
print(f'programs {len(progs)} dead {len(dead)} sites {tot} certain {sure} wrong {sum(map(len,wrong.values()))} on {len(wrong)} lines; likely and right {right}')
if show<0: print(why.most_common(15))
for (p,n),w in sorted(wrong.items(),key=lambda it:sum(len(x) for x in lines(it[0][0])[slice(*span(*it[0]) or (it[0][1]-1,it[0][1]))]))[:max(show,0)]:
    s=span(p,n) or (n,n)
    print('-----',p,n,w)
    for i in range(s[0],s[1]-1) if s[0]!=s[1] else [n-1]: print('   ',lines(p)[i])
    for _,t,want in w[:1]:
        for x in {t,*want}:
            if ':' in x: q,k=x.split(':'); print('      ',x,lines(q)[int(k)-1].strip()[:150])
