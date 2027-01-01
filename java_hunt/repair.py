# repair.py DIR : takes out of the sources each declaration and each test method that has an error; prints how many
import sys,re,random,collections as C
random.seed(7)
D=sys.argv[1]; at=C.defaultdict(set); n=0
for l in open(D+'.err'):
    p,k,_=l.split(' ',2)
    if p!='?': at[p].add(int(k))
for p,ks in at.items():
    L=open(f'{D}/{p}').read().split('\n'); dead=set()
    if 0 in ks:
        t=[i for i,x in enumerate(L) if re.match(r'  (static )?(<.*> )?void t\d+\(',x)]
        for j in t:
            if random.random()<.4:
                e=j
                while L[e]!='  }': e+=1
                dead.update(range(j,e+1))
        ks=[]
    for k in ks:
        i=k-1
        if i<0 or i in dead: continue
        j=i
        while j>=0 and not re.match(r'  (static )?(<.*> )?void t\d+\(',L[j]) and not L[j].startswith('}') and not (L[j]=='  }' and j!=i): j-=1
        if j>=0 and L[j].startswith('  ') and ' t' in L[j] and re.match(r'  (static )?(<.*> )?void t\d+\(',L[j]):
            e=j
            while L[e]!='  }': e+=1
            dead.update(range(j,e+1))
        elif re.match(r'(import| +[^ }]).*[;}]$',L[i]): dead.add(i)
        elif re.search(r'^ *(\w+ )*(class|interface) ',L[i]):
            L[i]=re.sub(r' (extends|implements) .*\{',' {',L[i]) if ' extends ' in L[i] or ' implements ' in L[i] else L[i]; n+=1
    n+=len(dead); open(f'{D}/{p}','w').write('\n'.join(x for i,x in enumerate(L) if i not in dead))
print(n)
