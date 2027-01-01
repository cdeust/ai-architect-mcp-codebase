# gen_raw.py SEED COUNT DIR : overloads over nested, raw and wildcard types, and lambdas for raw functional interfaces
import random,sys,os
R=random.Random(int(sys.argv[1])); N=int(sys.argv[2]); D=sys.argv[3]
G={'List':1,'Collection':1,'ArrayList':1,'Box':1,'Num':1,'Sub':1,'Iterable':1,'Map':2,'Pair':2}
UP={'List':['Collection','Iterable'],'ArrayList':['List','Collection','Iterable'],'Collection':['Iterable'],'Sub':['Box'],'Num':[],'Box':[],'Iterable':[],'Map':[],'Pair':[]}
LEAF=['String','Integer','Number','Object','CharSequence']
def ty(d,arg=False):
    r=R.random()
    if arg and r<.25:
        k=R.choice(['? extends ','? super ','?']); return '?' if k=='?' else k+ty(d-1)
    if d<=0 or r<.3: return R.choice(LEAF)
    g=R.choice(list(G)); 
    if R.random()<.3: return g
    if g=='Num': return 'Num<'+R.choice(['Integer','Number','?','? extends Integer'])+'>'
    t=g+'<'+', '.join(ty(d-1,True) for _ in range(G[g]))+'>'
    return t+('[]' if R.random()<.08 else '')
def head(t): return t.split('<')[0].split('[')[0]
def split(t):
    if '<' not in t or t.endswith(']'): return None
    b=t[t.index('<')+1:-1]; o=[];n=0;c=''
    for ch in b:
        n+=(ch=='<')-(ch=='>')
        if ch==',' and n==0: o.append(c.strip()); c=''
        else: c+=ch
    return o+[c.strip()]
def near(t,top=True):
    """a type close to t: a supertype, a raw one, one with another argument"""
    r=R.random(); a=split(t); h=head(t)
    if top and r<.45 and UP.get(h):
        u=R.choice(UP[h]); return near(u+t[len(h):],False) if R.random()<.5 else u+t[len(h):]
    if not a: return t if R.random()<.7 else ty(1)
    if r<.6: return h
    if h=='Num': return 'Num<'+R.choice(['Integer','Number','?'])+'>'
    i=R.randrange(len(a)); x=a[i]; w=x.startswith('?')
    y=R.random()
    if w: a[i]=R.choice(['?',x,x.replace('? extends ','').replace('? super ','') if x!='?' else '?'])
    elif y<.3: a[i]='? extends '+near(x,True)
    elif y<.4: a[i]='? super '+x
    elif y<.5: a[i]='?'
    else: a[i]=near(x,False)
    return h+'<'+', '.join(a)+'>'
def generic(t):
    """t with one leaf made a variable"""
    for l in R.sample(LEAF,len(LEAF)):
        if l in t and head(t)!=l: return t.replace('? extends '+l,'T',1) if '? extends '+l in t else t.replace(l,'T',1)
    a=split(t)
    return (head(t)+'<'+', '.join(['T']+a[1:])+'>') if a and head(t)!='Num' else t
def erase(t): return head(t)+('[]' if t.endswith(']') else '')
FN=[('Fa<T extends Number>','void go(T x)'),('Fb<T>','T go()'),('Fc<T extends List<String>>','void go(T x)'),('Fd<T, U extends T>','U go(T x)'),('Fe<T extends Comparable<T>>','T go(List<T> x)'),('Ff<T>','void go(List<String> x, T y)'),('Fg<T extends Number>','List<T> go(T[] x)')]
AR={'Fa':1,'Fb':0,'Fc':1,'Fd':1,'Fe':1,'Ff':2,'Fg':1}
for n in range(1,N+1):
    L=[f'package p{n};','import java.util.*;','class Box<T> { T val; T get() { return null; } static <S> Box<S> of(S it) { return null; } void with(Box<T> it) { } }','class Sub<T> extends Box<T> { }','class Num<T extends Number> { T val; T get() { return null; } List<T> all() { return null; } }','class Pair<A, B> { A a; B b; B get() { return null; } }','class Pb<A, B extends List<A>> { A a; B b; B get() { return null; } }']
    for a,b in FN: L.append(f'interface {a} {{ {b}; }}')
    sup=R.choice(['Fa','Fa<Integer>','Fa<T>']); L.append(f'interface Fh<T extends Number> extends {sup} {{ }}')
    sup=R.choice(['Fa','Fa<Integer>','Fb','Ff<Number>','Ff']); L.append(f'interface Fi extends {sup} {{ }}')
    ar=dict(AR,Fh=1,Fi={'Fa':1,'Fb':0,'Ff':2}[sup[:2]])
    L+=['class A {']
    for l in ['Object','String','Number','Integer','CharSequence','List<String>','Number[]','Comparable','Collection<Integer>']:
        L.append(f'  static void pick({l} x) {{ }}')
    L.append('  static void up(Number x) { }'); L.append('  static void up(Object x) { }'); L.append('  static void up(List<String> x) { }')
    T=[]; k=0
    for g in range(14):
        b=ty(R.choice([2,2,3])); 
        while head(b) in LEAF: b=ty(2)
        seen=set(); res=[]
        for _ in range(R.choice([2,2,3])):
            p=near(b); gen=R.random()<.35
            if gen: p=generic(p)
            if erase(p) in seen: p=R.choice(['Object','Iterable<?>',p])
            if erase(p) in seen or p=='T': continue
            seen.add(erase(p)); q='T' in p and gen
            r=('T' if R.random()<.6 else 'List<T>') if q else R.choice(['void','String','List<String>'])
            L.append(f"  static {('<T extends Number> ' if 'Num<' in p and 'T' in p.split('Num<')[1] else '<T> ') if q else ''}{r} f{g}({p} x) {{ {'' if r=='void' else 'return null; '}}}"); res.append(r)
        for _ in range(5):
            k+=1; v=R.choice([b,near(b),near(b),near(near(b))]); c=f'f{g}(x)'
            T+= [f'  void t{k}({v} x) {{','    '+(f'pick({c});' if 'void' not in res else c+';'),'  }']
    for f in ar:
        for _ in range(2):
            k+=1; w=f
            if f!='Fi' and R.random()<.3: w+='<?>' if f!='Fd' else '<?, ?>'
            x=['x','y'][:ar[f]]; body=' '.join(f'pick({i});' for i in x); ret={'Fb':' return "";','Fd':' return null;','Fe':' return null;','Fg':' return null;'}.get(f,'')
            if f=='Fi' and ar[f]==0: ret=' return "";'
            lam=f"({', '.join(x)}) -> {{ {body}{ret} }}"; z=R.random()
            if z<.5: s=f'{w} f = {lam};'
            elif z<.7 and ar[f]==1: s=f'{w} f = A::{R.choice(["up","pick"])};'
            else: s=f"pick(f.go({', '.join('null' for _ in x)}));" if f in('Fb','Fd','Fe','Fg') else f'{w} f = {lam};'
            T+=[f'  void t{k}({f} {"f" if s.startswith("pick") else "g"}) {{','    '+s,'  }']
    for e in ['new Num().get()','new Num<>().get()','new Num().val','new Num().all()','new Pb().b','new Pb().get()','new Box<>(){}.get()','new Box().get()','Box.of(new ArrayList()).get()','Box.of(new ArrayList<String>()).val','new Num[0][0].get()','((List) null).get(0)','((Num<?>) null).get()','((Num<? super Integer>) null).get()','((Pb<?, ?>) null).get()','((Num<? super Integer>) null).val','((Num<? super Integer>) null).all().get(0)','((Num<? super Integer>) null).all()','((Pb<String, ?>) null).get()','new Sub().get()','((Map.Entry) null).getKey()','((Box<? extends List>) null).get()','((Box<? super List>) null).get()','((Box<List>) null).val.get(0)']:
        if R.random()<.5: k+=1; T+=[f'  void t{k}() {{',f'    pick({e});','  }']
    L+=T+['}']; d=f'{D}/p{n}'; os.makedirs(d,exist_ok=True); open(d+'/A.java','w').write('\n'.join(L)+'\n')
