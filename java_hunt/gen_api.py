# gen_api.py SEED COUNT OUT : programs around the parts of the Java API that came after Java 8, or that left it since. Each in its package pN.
import random,re,sys,os
seed,count,out=int(sys.argv[1]),int(sys.argv[2]),sys.argv[3]; R=random.Random(seed)
pick=lambda l:l[R.randrange(len(l))]; c=lambda p:R.random()<p
T={}
for l in open('../api/new.tsv'):
    n,d,a=l.rstrip('\n').split('\t'); T[n]=(d,a.split())
OK=re.compile(r'^java\.(lang|util|io|nio|net|time|math|text|security|sql)\b'); NO=re.compile(r'foreign|java\.lang\.(Enum|Record)$|StringTemplate|ScopedValue|StructuredTask|\.runtime')
def split(s):
    o,d,b=[],0,''
    for x in s:
        d+= (x=='<')-(x=='>')
        if x==',' and d==0: o.append(b); b=''
        else: b+=x
    return o+[b] if b else o
METH=re.compile(r'^((?:(?:public|protected|static|abstract|default|final) )*)(<.*?> (?=\S+ \w+\()|<(?:[^<>]|<(?:[^<>]|<(?:[^<>]|<[^<>]*>)*>)*>)*>)?(.*?) ?(\w+)\((.*)\)$')
info={}
for n,(d,a) in T.items():
    if not OK.match(n) or NO.search(n): continue
    head,body=d.split('{',1); body=body.rstrip('}').replace('{}',';')
    fs,ms=[],[]
    for x in body.split(';'):
        if not x: continue
        if '(' in x:
            m=METH.match(x); ms.append(m and dict(mods=m[1].split(),g=m[2] or '',ret=m[3],name=m[4],ps=[p.rsplit(' ',1)[0] for p in split(m[5])],ctor=not m[3]))
        else: p=x.split(' '); fs.append((p[:-2],p[-2],p[-1]))
    h=re.match(r'((?:\w+ )*)(class|interface) (\w+)(<.*)?',head); g=''
    rest=h[4] or ''
    if rest:
        k=0
        for i,x in enumerate(rest):
            k+=(x=='<')-(x=='>')
            if k==0: g=rest[:i+1]; break
    vs=[re.match(r'\w+',v)[0] for v in split(g[1:-1])] if g else []
    at=dict(x.split('=') for x in a if '=' in x)
    info[n]=dict(mods=h[1].split(),kind=h[2],vs=vs,fs=fs,ms=ms,late=[int(k[1:]) for k in at if k[0]=='m' and int(at[k])>8],lf=[int(k[1:]) for k in at if k[0]=='f'],gone=[k[1:] for k in at if k[0]=='-'],links=[k[1:] for k in at if k[0]=='^'],born=int(next((x[1:] for x in a if re.match(r't\d',x)),0)),ctor=any(m and m['ctor'] and not m['ps'] for m in ms))
late=[(n,i) for n,t in info.items() for i in t['late'] if t['ms'][i] and not t['ms'][i]['ctor']]
subs=[(n,i) for n,i in late if 'final' not in info[n]['mods'] and (info[n]['kind']=='interface' or info[n]['ctor']) and not info[n]['born']]
gone=[(n,g) for n,t in info.items() for g in t['gone'] if re.match(r'\w+$',g) and 'final' not in t['mods'] and (t['kind']=='interface' or t['ctor'])]
links=[(n,l) for n,t in info.items() for l in t['links'] if not t['vs']]
SUPERS={}
ARG=['String','Integer','Long','String','Object']
def see(t,name='see'):
    """overloads that tell one type from those around it"""
    e=re.sub(r'<.*>','<?>' ,t) if '<' in t else t
    l=[x for x in dict.fromkeys([e]+R.sample(['Object','String','Integer','int','long','CharSequence','Comparable<?>','java.io.Serializable','Number','java.util.Collection<?>','java.util.List<?>','Iterable<?>','java.nio.Buffer','AutoCloseable','boolean','double','Object...'],R.randint(1,5)))]
    R.shuffle(l); return [f'  static void {name}({x} a) {{ }}' for x in l]
def sub(x,vs,to):
    for v,t in zip(vs,to): x=re.sub(rf'(?<![\w.]){v}(?![\w.])',t,x)
    return x
def erasev(x): return re.sub(r'(?<![\w.])[A-Z]\w?(?![\w.])','Object',x)
def widen(p):
    if p.endswith('...'): return p
    return pick([p,'Object','Object',re.sub(r'<.*>','<?>',p),p,'long' if p in('int','short','char','byte') else p,'double' if p in('int','long','float') else p])
def program(n):
    k=R.randrange(8); L=[]; H=[f'package p{n};']; C=[]; q=None
    def params(ps): return ', '.join(f'{p} x{i}' for i,p in enumerate(ps))
    def args(ps): return ', '.join(pick([f'x{i}',f'x{i}',f'x{i}','null' if p not in('int','long','double','float','char','short','byte','boolean') and c(.1) else f'x{i}']) for i,p in enumerate(ps))
    if k in(0,1,2):   # a subclass with a near method, and an interface beside
        t,i=pick(subs); I=info[t]; m=I['ms'][i]; to=[pick(ARG) for _ in I['vs']]; f=lambda x:erasev(sub(x,I['vs'],to))
        ps=[f(p) for p in m['ps']]; full=t+('<%s>'%', '.join(to) if to else ''); ret=pick(['Integer','String','int','Object','void','long',f(m['ret'])])
        mine=[widen(p).replace('...','[]') for p in ps]
        v=R.randrange(4)
        if v==0 or mine==ps: mine=mine[:R.randint(0,len(mine))]+['Object...']
        elif v==1 and mine: mine=mine[:-1]+[pick(['Object','Object...',mine[-1]])]
        st='static ' if c(.15) else ''; g=pick(['','','<Z> ']); body='{ }' if ret=='void' else '{ return %s; }'%('0' if ret in('int','long') else 'null')
        decl=f'  public {st}{g}{ret} {m["name"]}({", ".join(f"{p} a{j}" for j,p in enumerate(mine))}) {body}'
        up=pick([' extends ',]) if I['kind']=='class' else ' implements '
        side=c(.4)
        if side: L+=['interface Side {',decl.replace('public static','static').replace('public','default'),'}']
        base=c(.3)
        L+=[f'abstract class Sub{up}{full}{(", " if I["kind"]=="interface" else " implements ")+"Side" if side else ""} {{'] + ([] if side and c(.6) else [decl]) + ['}']
        if base: L+=['abstract class Low extends Sub { }']
        who='Low' if base else 'Sub'; call=f'x.{m["name"]}({args(ps)})'.replace('x.','it.',1)
        C+=see(pick([ret if ret!='void' else 'int',f(m['ret'])])) if m['ret']!='void' else []
        C+=[f'  void t0({params([who]+ps).replace("x0","it",1) if False else who+" it"+(", "+params([p.replace("...","[]") for p in ps]) if ps else "")}) {{',f'    {call};']
        if m['ret']!='void' or ret!='void': C+=[f'    see(it.{m["name"]}({args(ps)}));' if c(.7) else f'    var v = it.{m["name"]}({args(ps)}); see(v);'] if C and 'see' in C[0] else []
        C+=['  }']
        inner=c(.35)
        if inner: C+=[pick([f'  void {m["name"]}({", ".join(f"{p} a{j}" for j,p in enumerate(mine))}) {{ }}',f'  static int {m["name"]}(Object... a) {{ return 0; }}']),f'  abstract class In{up}{full} {{',f'    void t1({params([p.replace("...","[]") for p in ps])}) {{',f'      {m["name"]}({args(ps)});','    }','  }']
    elif k==3:   # what a younger method gives
        t,i=pick(late); I=info[t]; m=I['ms'][i]; to=[pick(ARG) for _ in I['vs']]; f=lambda x:erasev(sub(x,I['vs'],to)); ps=[f(p).replace('...','[]') for p in m['ps']]
        on=t if 'static' in m['mods'] else 'it'; full=t+('<%s>'%', '.join(to) if to else '')
        C+=see(f(m['ret'])) if m['ret']!='void' else []
        C+=[f'  void t0({full} it{", "+params(ps) if ps else ""}) {{',f'    see({on}.{m["name"]}({args(ps)}));' if m['ret']!='void' else f'    {on}.{m["name"]}({args(ps)});','  }']
    elif k==4 and links:
        t,l=pick(links); g=info.get(l,{}).get('vs'); C+=[f'  static void see({l}{"<?>" if g else ""} a) {{ }}','  static void see(Object a) {{ }}'.replace('{{','{').replace('}}','}')]+([f'  static void see({pick(["CharSequence","java.io.Serializable","Runnable","Object..."])} a) {{ }}'] if c(.5) else [])
        C+=[f'  static <T extends {l}{"<T>" if g and c(.5) else "<?>" if g else ""}> void low(T a) {{ }}','  static void low(Object a) { }',f'  void t0({t} it) {{','    see(it);','    low(it);',f'    see({pick(["true","false"])} ? it : null);','  }']
        if 'final' not in info[t]['mods'] and info[t]['ctor']: L+=[f'abstract class Sub extends {t} {{ }}']; C+=['  void t1(Sub it) {','    see(it);','    low(it);','  }']
    elif k==5:   # a member that left
        t,g=pick(gone); I=info[t]; to=[pick(ARG) for _ in I['vs']]; full=t+('<%s>'%', '.join(to) if to else ''); up=' extends ' if I['kind']=='class' else ' implements '
        ps=pick([[],['Object'],['Throwable'],['int'],['String'],['Object...'],['Class<?>'],['Object','Object']]); a=[p.replace('...','[]').replace('Object','String') for p in ps]
        L+=[f'abstract class Sub{up}{full} {{',f'  public {pick(["void","int"])} {g}({", ".join(f"{p} a{j}" for j,p in enumerate(ps))}) {{ throw new Error(); }}','}']
        C+=[f'  void {g}({", ".join(f"{p} a{j}" for j,p in enumerate(ps))}) {{ }}',f'  void t0(Sub it{", "+params(a) if a else ""}) {{',f'    it.{g}({args(a)});','  }',f'  abstract class In{up}{full} {{',f'    void t1({params(a)}) {{',f'      {g}({args(a)});','    }','  }']
    elif k==6:   # a younger type that one of the project hides, or that hides it
        new=[x for x,t in info.items() if t['born'] and not t['vs'] and re.match(r'java\.(lang|util|util\.\w+|net|time|io)\.[A-Z]\w*$',x)]; t=pick(new); pk,s=t.rsplit('.',1)
        q=f'package q{n};\npublic class {s} {{\n  public static void note() {{ }}\n  public void go() {{ }}\n}}\n',s
        H+=[x for x in R.sample([f'import {pk}.*;',f'import q{n}.*;'],2)]+([f'import q{n}.{s};'] if c(.15) else [])
        if c(.2): L+=[f'class {s} {{','  static void note() { }','  void go() { }','}']
        C+=[f'  static void see({s} a) {{ }}','  static void see(Object a) { }',f'  void t0({s} it) {{','    it.go();',f'    {s}.note();','    see(it);','  }']
    else:   # a younger member type, or a younger field
        inner=[(x.rsplit('.',1)[0],x.rsplit('.',1)[1]) for x,t in info.items() if t['born'] and x.rsplit('.',1)[0] in info and not info[x.rsplit('.',1)[0]]['born'] and 'final' not in info[x.rsplit('.',1)[0]]['mods'] and (info[x.rsplit('.',1)[0]]['ctor'] or info[x.rsplit('.',1)[0]]['kind']=='interface')]
        fields=[(x,t['fs'][i]) for x,t in info.items() for i in t['lf'] if 'final' not in t['mods'] and (t['ctor'] or t['kind']=='interface') and i<len(t['fs'])]
        if c(.5) or not fields:
            t,s=pick(inner); up=' extends ' if info[t]['kind']=='class' else ' implements '; g='<%s>'%', '.join(['String']*len(info[t]['vs'])) if info[t]['vs'] else ''
            L+=[f'class {s} {{','  static void note() { }','  void go() { }','}',f'abstract class Sub{up}{t}{g} {{',f'  void t0({s} it) {{','    it.go();',f'    {s}.note();','  }','}']
        else:
            t,(_,ty,s)=pick(fields); up=' extends ' if info[t]['kind']=='class' else ' implements '; g='<%s>'%', '.join(['String']*len(info[t]['vs'])) if info[t]['vs'] else ''; o=pick(['int','String','Object','Integer'])
            C+=see(o)+see(ty)[:1]+[f'  {o} {s};',f'  abstract class In{up}{t}{g} {{','    void t0() {',f'      see({s});','    }','  }']
            C=list(dict.fromkeys(C[:-5]))+C[-5:] if False else C
    L+=['class Main {',*C,'}']
    f={f'p{n}/A.java':'\n'.join(H+L)+'\n'}
    if q: f[f'q{n}/{q[1]}.java']=q[0]
    return f
for n in range(count):
    for path,text in program(n).items():
        text=re.sub(r'(void t\d\(.*\)) \{',r'\1 throws Exception {',text); p=f'{out}/{path}'; os.makedirs(os.path.dirname(p),exist_ok=True); open(p,'w').write(text)
