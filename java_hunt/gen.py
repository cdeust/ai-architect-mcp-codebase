# gen.py SEED COUNT OUT : COUNT small random Java programs, each in its own package pN (and qN), one call target per line.
import random,re,sys,os
seed,count,out=int(sys.argv[1]),int(sys.argv[2]),sys.argv[3]
R=random.Random(seed)
PR=['int','long','byte','char','short','double','float','boolean']
BX=dict(int='Integer',long='Long',byte='Byte',char='Character',short='Short',double='Double',float='Float',boolean='Boolean')
LIB=['Object','String','CharSequence','Number','Integer','Long','Character','Byte','Short','Double','Comparable<String>','Comparable<Integer>','Runnable','StringBuilder','List<String>','List<Integer>','Collection<String>','ArrayList<String>','List<?>','List<? extends Number>','Iterable<String>','Map<String,Integer>','Set<Long>','int[]','String[]','Object[]','Integer[]','List<Object>','List','Serializable','Optional<String>','Class<?>','Class<String>','Supplier<String>','Function<String,Integer>','Predicate<String>','Supplier<Integer>','Callable<String>','Consumer<String>','IntFunction<String>','ToIntFunction<String>','UnaryOperator<String>','BiFunction<String,Integer,String>','IntSupplier','Comparator<String>']
FAM=[['Object','String','CharSequence','Comparable<String>','Serializable','X','Object...','String...','X...','Comparable<X>'],
 ['int','long','Integer','Object','double','Number','X','byte','char','short','Long','Comparable<Integer>','Serializable','int...','long...','Object...','float','Character'],
 ['List<String>','Collection<String>','Iterable<String>','Object','ArrayList<String>','List<?>','List<X>','List','Collection<X>','X','List<? extends X>','List<? super X>'],
 ['Supplier<String>','Callable<String>','Runnable','Object','Supplier<X>','Supplier<Integer>','IntSupplier','Callable<X>'],
 ['Function<String,Integer>','Consumer<String>','Predicate<String>','UnaryOperator<String>','ToIntFunction<String>','Fa','Fb','Fc<String>','Fc<Integer>','Function<String,X>','Function<X,X>','IntFunction<String>','Consumer<X>'],
 ['BiFunction<String,Integer,String>','Comparator<String>','BiFunction<String,String,X>','Object'],
 ['G<String>','G<Integer>','G<?>','Object','G<X>','G','G<? extends Number>','X'],
 ['Class<?>','Class<String>','Class<X>','Object','Serializable','X'],
 ['int[]','String[]','Object[]','Object','X[]','Integer[]','Serializable','X','int...','String...','Object...'],
 ['Rec','Sq','Sa','Object','E','X','Comparable<E>'],
 ['Map<String,Integer>','Map<X,Integer>','Map<String,X>','Object','Map<?,?>','X'],['Optional<String>','Optional<X>','Object','Optional<?>','X']]
def c(p): return R.random()<p
def pick(l): return l[R.randrange(len(l))]
class Prog:
    def __init__(s,n):
        s.n=n; s.p=f'p{n}'; s.q=f'q{n}'; s.k=0
        s.ni=R.randint(1,3); s.nc=R.randint(2,4)
        s.iface=[f'I{i}' for i in range(s.ni)]; s.cls=[f'C{i}' for i in range(s.nc)]
        s.gi={i:c(.35) for i in s.iface}; s.gc={i:c(.4) for i in s.cls}
        s.qc=c(.5)
        s.own=[]   # usable own types
        for i in s.iface+s.cls:
            g=s.gi.get(i) or s.gc.get(i)
            s.own+= [f'{i}<String>',f'{i}<Integer>',f'{i}<?>',i] if g else [i,i]
        s.own+=['E','Rec','G<String>','G<Integer>','G<Object>','G<?>','G<? extends Number>','G<C0%s>'%('<String>' if s.gc['C0'] else ''),'Fa','Fb','Fc<String>','Fc<Integer>','Sq','Sa']
        if s.qc: s.own+=['Q0','Q1','Q0']
        s.names=['m','n','k']; s.sig={}; s.on=''; s.hs=[]
    def ty(s,own=.5,prim=.3,var=()):
        if var and c(.25): return pick(var)
        if c(prim): return pick(PR)
        if c(own): return pick(s.own)
        return pick(LIB)
    def ref(s,var=()): return s.ty(prim=0,var=var)
    # ---- expressions: loosely typed; javac throws away what is wrong
    def e(s,d,env,want=None):
        r=R.random()
        if want and c(.75):
            x=s.of(want,d,env)
            if x: return x
        if d<=0 or r<.12: return s.leaf(env)
        if r<.20 and s.sig: return s.sigcall(d-1,env)
        if r<.22: return pick(s.names+['f','g','st'])+'('+s.args(d-1,env)+')'
        if r<.27: return f'({s.e(0 if c(.5) else d-1,env,"boolean")} ? {s.e(d-1,env,want)} : {s.e(d-1,env,want)})' if c(.6) else f'{pick(["b0","true","i0 > 1"])} ? {s.e(d-1,env,want)} : {s.e(d-1,env,want)}'
        if r<.32: return f'switch (i0) {{ case 0 -> {s.e(d-1,env,want)}; case 1 -> {{ yield {s.e(d-1,env,want)}; }} default -> {s.e(d-1,env,want)}; }}'
        if r<.40: return f'{pick(["id","make","one","first","pair","bound","arr","wrap","opt","two","cmp","lst","sup","app"])}({s.args(d-1,env,R.randint(0,2))})'
        if r<.45: return f'({s.ty()}) {s.leaf(env)}'
        if r<.50: return f'{s.leaf(env)} {pick(["+","-","*","<","==","&","<<","&&","/"])} {s.leaf(env)}'
        if r<.60: return f'{s.recv(d-1,env)}.{pick(s.names+["get","val","self","of","other","next"])}({s.args(d-1,env)})'
        if r<.65: return f'{s.recv(d-1,env)}.{pick(["fl","v","w","nx","out"])}'
        if r<.70: return s.new(d-1,env)
        if r<.80: return s.fun(d-1,env)
        if r<.84: return pick(['l0.get(0)','m0.get("a")','l1.get(0)','a0[0]','a1[0]','l0.iterator().next()','l0.stream().map(x -> x.length()).toList().get(0)','l0.stream().map(String::length).findFirst().get()','Optional.of(1).get()','List.of(1, 2L).get(0)','Arrays.asList(1, 2).get(0)','Map.of("a", 1L).get("a")','l0.toArray(new String[0])','l0.stream().collect(Collectors.toList())','l0.stream().collect(Collectors.groupingBy(x -> x.length()))','Stream.of("a").reduce("", (x, y) -> x + y)','Objects.requireNonNull(s0)','Collections.emptyList()','Collections.max(l1)','new ArrayList<>(l0)','Map.entry("a", 1).getKey()','m0.entrySet().iterator().next().getValue()','Stream.of(1, 2).mapToInt(x -> x).sum()','l0.getClass()','s0.getClass()','this.getClass()','Optional.of("a").map(x -> 1).orElse(null)','Optional.ofNullable(s0).orElseGet(() -> "a")'])
        if r<.86: return f'({s.e(d-1,env,want)})'
        if r<.88: return f'(i1 {pick(["=","+=","-="])} {s.leaf(env)})'
        if r<.90: return pick(['i0++','-i0','~i0','!b0','+c0','-b1','++i1','c0++'])
        if r<.93: return f'new {pick(["int[]","String[]","Object[]","Integer[]","long[]"])} {{ {s.leaf(env)} }}'
        if r<.96: return f'{pick(["super","this","C0.this","super"])}.{pick(s.names)}({s.args(d-1,env)})'
        return f'{pick(s.cls+["S0"])}.{pick(["st","make","id"]+s.names)}({s.args(d-1,env)})'
    def leaf(s,env):
        if env and c(.55): return pick(env)
        return pick(['1','1','0','200','-1','1L','1.5','1f',"'a'",'"a"','null','true','s0','i0','b0','l0','l1','a0','a1','o0','c0','b1','n0','sh','this','fl','v','K','KB','E.X','w','int.class','String.class','ig','lg','cs','Integer.MAX_VALUE','nx'])
    def args(s,d,env,n=None):
        if n is None: n=pick([0,1,1,1,1,2,2,3])
        return ', '.join(s.e(d if c(.5) else 0,env) for _ in range(n))
    def recv(s,d,env):
        r=R.random()
        if r<.35: return pick(['c0v','c1v','gs','gi','go','iv','gx','rc','gt'])
        if r<.5: return 'this'
        if r<.6 and env: return pick(env)
        if r<.7: return s.new(d,env)
        if r<.75: return 'super'
        x=s.e(d,env); return f'({x})'
    def new(s,d,env):
        r=R.random()
        if r<.5: 
            k=pick(s.cls); g='' if not s.gc[k] else pick(['<>','<String>','<Integer>',''])
            return f'new {k}{g}({s.args(d,env)})'+(' { }' if c(.08) else '')
        if r<.75: return f'new G{pick(["<>","<String>","<Object>","<>",""])}({s.args(d,env,pick([0,1]))})'
        if r<.82: return f'{pick(["gs","gx","go","new G<String>()"])}.new In{pick(["<>","<Integer>","<String>","<>"])}({s.args(d,env,pick([0,1]))})'
        if r<.9: return f'new Rec({s.args(d,env,2)})'
        return pick(['new StringBuilder()','new ArrayList<>()','new ArrayList<String>()','new Object()','new HashMap<>()','new Sa()'])
    def fun(s,d,env):
        r=R.random(); v=pick(['x','y','z'])
        b=s.e(d,env+[v,v,v]); 
        if r<.2: return f'() -> {s.e(d,env)}'
        if r<.45: return f'{v} -> {b}'
        if r<.5: return f'({v}, u) -> {b}'
        if r<.6: return f'({s.ty()} {v}) -> {b}'
        if r<.68: return f'{v} -> {{ return {b}; }}'
        if r<.72: return f'{v} -> {{ var t = {b}; return t; }}'
        if r<.75: return f'() -> {{ {pick(s.names)}({s.args(0,env)}); }}'
        return pick(['String::length','String::valueOf','Integer::parseInt','Object::toString','this::m','this::n','super::m','C0::new','G::new','ArrayList::new','String::isEmpty','C0::st','this::k','s0::concat','Integer::valueOf','int[]::new','C1::m','Rec::new','E::valueOf','Integer::compare','String::compareTo','C0::k'])
    def of(s,t,d,env):
        """an expression that is likely of the type t"""
        if env and c(.15): return pick(env)
        if c(.12): return s.wrapof(t,d,env)
        T={'boolean':['b0','true','i0 > 0','s0.isEmpty()','!b0','o0 instanceof String','l0.isEmpty()'],
           'int':['1','i0','K','s0.length()','c0 + 1','i0 + b1','(int) 1L','ig','l0.size()','b1','c0',"'a'",'a0[0]','i0++','l1.get(0)','-1'],
           'long':['1','1L','i0','lg','c0','i0 + 1L'],'byte':['b1','(byte) 1','(Byte) null'],'char':['c0',"'a'",'(char) 1'],'short':['sh','b1','(short) 1'],
           'double':['1','1.5','1f','i0','lg','1L',"'a'"],'float':['1f','1','i0','1L'],
           'String':['s0','"a"','s0 + 1','l0.get(0)','id("a")','null','a1[0]','gs.get()','gs.val','String.valueOf(1)','make()','first(l0)','"a" + o0'],
           'Object':['o0','s0','1','i0','null','new Object()','a0','l0','"a"',"'a'",'this','b0','id(1)','make()','o0.getClass()'],
           'CharSequence':['cs','s0','"a"','null','new StringBuilder()'],'Number':['n0','1','ig','1.5','lg','i0'],'Integer':['ig','1','i0','l1.get(0)','gi.get()','id(1)','null','make()','K'],
           'Long':['lg','1L','null'],'Character':["'a'",'c0','(Character) null'],'Byte':['b1'],'Short':['sh'],'Double':['1.5','1d'],
           'Comparable<String>':['s0','"a"'],'Comparable<Integer>':['ig','1'],'StringBuilder':['new StringBuilder()','null'],
           'List<String>':['l0','new ArrayList<>()','lst()','one("a")','Collections.emptyList()','List.of()','List.of("a")','new ArrayList<String>()','Arrays.asList("a")','l0.stream().collect(Collectors.toList())'],
           'List<Integer>':['l1','new ArrayList<>()','lst()','one(1)','List.of(1)','l0.stream().map(x -> x.length()).toList()'],'Collection<String>':['l0','lst()','m0.keySet()','new ArrayList<>()'],
           'ArrayList<String>':['new ArrayList<>()','new ArrayList<String>()'],'List<?>':['l0','l1','lst()'],'List<? extends Number>':['l1','lst()','one(1)'],'Iterable<String>':['l0','lst()','m0.keySet()'],
           'Map<String,Integer>':['m0','new HashMap<>()','pair("a", 1)','Map.of()','make()'],'Set<Long>':['new HashSet<>()','Set.of(1L)'],'int[]':['a0','new int[0]','null'],'String[]':['a1','new String[0]','arr("a")'],'Object[]':['a1','new Object[0]','arr(1)'],
           'Integer[]':['gt.get()','arr(1)','new Integer[0]'],'List<Object>':['lst()','new ArrayList<>()','one(o0)','one("a")'],'List':['l0','l1','lst()'],'Serializable':['s0','1','a0','new ArrayList<>()'],'Optional<String>':['opt("a")','Optional.of(s0)','Optional.empty()'],
           'Class<?>':['String.class','int.class','o0.getClass()','s0.getClass()'],'Class<String>':['String.class'],'E':['E.X','E.valueOf("a")','null'],'Rec':['rc','new Rec("a", 1)'],
           'Sq':['new Sa()','new Sb(1, null)'],'Sa':['new Sa()'],'G<String>':['gs','new G<>()','new G<>("a")','wrap("a")','gs.self()','gi.of("a")','new G<String>()','make()'],'G<Integer>':['gi','new G<>()','new G<>(1)','wrap(1)','gs.of(1)'],
           'G<Object>':['new G<>()','wrap(o0)','wrap("a")','new G<>(1)'],'G<?>':['gs','gi','go','new G<>()','wrap(1)'],'G<? extends Number>':['gi','gx','wrap(1)','new G<>()'],'X':['"a"','1','s0','ig','1L',"'a'",'null','l0','gs','i0'],'T':['make()','null','v'],
           'X[]':['a1','arr(1)','gt.get()'],'List<X>':['l0','l1','lst()','one(1)','new ArrayList<>()'],'List<? extends X>':['l0','l1','one("a")'],'List<? super X>':['l0','l1','lst()'],'G<X>':['gs','gi','wrap("a")','new G<>()','gx'],'Class<X>':['String.class','Integer.class','s0.getClass()'],'Comparable<X>':['s0','1']}
        if t in T: return pick(T[t])
        F={'Runnable':(0,None),'Supplier<String>':(0,'String'),'Supplier<Integer>':(0,'Integer'),'Supplier<X>':(0,'X'),'Callable<String>':(0,'String'),'IntSupplier':(0,'int'),'Function<String,Integer>':(1,'Integer'),'Function<X,X>':(1,'X'),
           'Predicate<String>':(1,'boolean'),'Consumer<String>':(1,None),'Consumer<X>':(1,None),'IntFunction<String>':(1,'String'),'ToIntFunction<String>':(1,'int'),'UnaryOperator<String>':(1,'String'),'BiFunction<String,Integer,String>':(2,'String'),
           'Comparator<String>':(2,'int'),'Fa':(1,'int'),'Fb':(1,None),'Fc<String>':(1,'String'),'Fc<Integer>':(1,'Integer')}
        if t in F:
            n,r=F[t]
            if c(.25): return pick([['this::m','C0::new','G::new','C0::st','String::new','s0::length','s0::toString','this::k','C0::make'],['String::length','String::valueOf','Integer::parseInt','String::isEmpty','Object::toString','this::m','this::n','C0::new','G::new','C0::st','s0::concat','Integer::valueOf','System.out::println','String::trim','E::valueOf'],['String::compareTo','this::m','this::k','C0::st','String::concat','Rec::new','Objects::equals']][n])
            v=pick(['x','y','z']); ps=['()',v,f'({v}, u)'][n]; e2=env+[v,v] if n else env
            if r is None: 
                return f'{ps} -> {{ {pick(["","return;",s.sigcall(0,e2)+";","throw new Error();"])} }}' if c(.5) else f'{ps} -> {s.sigcall(0,e2)}'
            b=(s.of(r,d-1,e2) if c(.8) else s.e(d-1,e2)) if c(.9) else s.sigcall(0,e2)
            if n==1 and c(.25): b=pick({'int':[v+'.length()',v+'.hashCode()'],'Integer':[v+'.length()',v],'String':[v,v+'.trim()',v+' + 1'],'boolean':[v+'.isEmpty()',v+' == null'],'X':[v]}.get(r,[b]))
            return f'{ps} -> {b}' if c(.75) else f'{ps} -> {{ return {b}; }}' if c(.7) else f'{ps} -> {{ if (b0) throw new Error(); return {b}; }}'
        k=t.split('<')[0]
        if k in s.cls: 
            g=s.gc[k]; return pick([f'new {k}{"<>" if g else ""}()']*3+(['c0v'] if k=='C0' else ['c1v'] if k=='C1' else [f'new {k}()'])+['null','id(new %s%s())'%(k,t[len(k):].replace('?','String')), 'make()','this'])
        if k in s.iface: return pick(['iv','make()','null',*(f'new {x}{"<>" if s.gc[x] else ""}()' for x in s.cls),'c1v','(%s) null'%t])
        if k in('Q0','Q1'): return pick([f'new {k}()','new Q0()','null'])
        return None
    def wrapof(s,t,d,env):
        x=s.of(t,d-1,env) or 'null'; y=s.of(t,d-1,env) or 'null'
        return pick([f'id({x})',f'(b0 ? {x} : {y})',f'b0 ? {x} : {y}',f'switch (i0) {{ case 0 -> {x}; default -> {y}; }}',f'sup(() -> {x})',f'({x})',f'two({x}, {y})',f'app({x}, x -> x)',f'(({t}) {x})',f'switch (i0) {{ case 0: yield {x}; default: {{ yield {y}; }} }}',f'i0 > 1 ? {x} : b0 ? {y} : {x}',f'sup(() -> {{ if (b0) return {x}; return {y}; }})',f'Optional.of({x}).get()',f'one({x}).get(0)',f'new G<>({x}).get()',f'wrap({x}).val',f'{x}'])
    def sigcall(s,d,env,name=None):
        """a call that suits one of the signatures, most of the time"""
        name=name or (pick(s.hs) if s.hs and c(.6) else pick(list(s.sig))); on,ps,va=pick(s.sig[name])
        if va: ps=ps[:-1]+[ps[-1]]*pick([0,1,1,2])
        a=[pick(env) if env and c(.3) else s.odd(env) if c(.25) else (s.of(p,d,env) if c(.86) else s.e(d,env)) or s.leaf(env) for p in ps]
        r=''
        if on=='S0': r='S0.'
        elif on in s.cls: r=pick(['c0v.' if on=='C0' else 'c1v.' if on=='C1' else f'new {on}().']+['','','this.','super.']+[f'new {on}{"<>" if s.gc[on] else ""}().'])
        elif on in s.iface: r=pick(['iv.','','c0v.','c1v.','this.'])
        elif on=='G': r=pick(['gs.','gi.','gx.','new G<String>().','go.','new G<>("a").'])
        elif on=='Rec': r='rc.'
        elif on in('Q0','Q1','Q2'): r=pick([on+'.',f'new {on}().','',''])
        if r and c(.06): r+=pick(['<String>','<Integer>','<Object>','<String, Integer>'])
        return f'{r}{name}({", ".join(a)})'
    # ---- declarations
    def callee(s,name,var=(),static=None,n=None,rets=None,mods=('','','public ','protected ')):
        n=pick([0,1,1,1,1,2,2,3]) if n is None else n
        st='static ' if (c(.4) if static is None else static is True or (static is not False and c(static))) else ''
        if st: var=()
        ps=[s.ty(var=var) for _ in range(n)]
        g=''
        if c(.18):
            g=pick(['<X> ','<X extends Number> ','<X extends Comparable<X>> ','<X, Y extends X> ','<X extends CharSequence & Comparable<X>> '])
            vs=['X','X','List<X>','X[]','Supplier<X>','Function<X,X>','G<X>','Class<X>','Consumer<X>','Comparable<X>','List<? extends X>','List<? super X>']
            ps=[pick(vs) if c(.7) else q for q in ps]
        va=''
        if ps and c(.15): va='...'
        s.sig.setdefault(name,[]).append((s.on,list(ps),bool(va)))
        ps=[f'{q} a{i}' for i,q in enumerate(ps)]
        if va: ps[-1]=ps[-1].replace(' a',va+' a')
        ret=s.ret(var)
        if g and c(.5): ret=pick(['X','List<X>','G<X>','X[]','Optional<X>'])
        return pick(mods),st,g,ret,name,', '.join(ps)
    def fams(s,L):
        """overloads of one name whose parameters are close to each other"""
        own=[s.own[i] for i in range(0,len(s.own)) if s.own[i][0] in 'ICQ']
        fam=pick(FAM) if c(.8) else [pick(own) for _ in range(4)]+['Object','X']
        name=f'h{len(s.hs)}'; s.hs.append(name); n=pick([1,1,1,2,2,3]); other=pick(FAM); seen=set()
        for _ in range(R.randint(2,6)):
            ps=[pick(fam if i==0 or c(.5) else other) for i in range(n)]
            if c(.12): ps=ps[:-1] if c(.5) else ps+[pick(fam)]
            ps=[p.replace('...','') if i<len(ps)-1 else p for i,p in enumerate(ps)]
            if tuple(ps) in seen: continue
            seen.add(tuple(ps)); va=bool(ps) and ps[-1].endswith('...'); ps=[p.replace('...','') for p in ps]
            g=pick(['<X> ','<X> ','<X extends Number> ','<X extends Comparable<X>> ','<X extends CharSequence> ','<X extends Object & Comparable<? super X>> ','<X extends Serializable> ']) if any(re.search(r'\bX\b',p) for p in ps) else ''
            s.sig.setdefault(name,[]).append(('local',ps,va)); q=[f'{p}{"..." if va and i==len(ps)-1 else ""} a{i}' for i,p in enumerate(ps)]
            ret=s.ret(); L.append(f'  static {g}{ret} {name}({", ".join(q)}) '+s.body(ret))
    def odd(s,env):
        k=pick(s.cls); a='<>' if s.gc[k] else ''
        return pick(['gs.next().w','gs.next().v','gs.next().out()','gi.next().w','gi.next().out()','gs.new In<String>()','gs.new In<>(1)','gs.new In<String>().get()','gs.new In<Integer>().w','make()','lst()','id(null)','new G<>()','new G<>().get()','new ArrayList<>()','new ArrayList<>().get(0)','lst().get(0)','one(null)','wrap(null).val','opt(null)','Optional.empty()','List.of()','Map.of()','Collections.emptyList()','gs.getClass()','rc.getClass()','l0.getClass()','id(s0).getClass()','new Object().getClass()','getClass()',f'new {k}{a}().getClass()',f'new {k}{a}()',
          'go.get()','go.self()','gx.get()','gx.val','gx.nx.val','go.of(1)','go.other(x -> x)','gs.other(x -> x.length())','two(1, "a")','two(1, 1L)','two(l0, l1)','b0 ? 1 : "a"','b0 ? 1 : 1L','b0 ? null : 1',"b0 ? 'a' : 1","b0 ? 'a' : i0",'b0 ? b1 : 1','b0 ? b1 : sh','b0 ? ig : 1.5','b0 ? ig : null','b0 ? l0 : l1','b0 ? a0 : null','b0 ? new G<>() : gs','switch (i0) { case 0 -> 1; default -> 1L; }','switch (i0) { case 0 -> "a"; default -> 1; }','switch (i0) { case 0 -> null; default -> 1; }',"switch (i0) { case 0 -> 'a'; default -> 1; }",'switch (i0) { case 0 -> b1; default -> 1; }','switch (i0) { case 0 -> ig; default -> i0; }','(Runnable & Serializable) () -> { }','(Comparable<String> & CharSequence) s0','gs.val + 1','c0 + c1v','c0++','-b1','+c0','i0 += 1.5','s0 += 1','o0 = 1','a1.clone()','a0.clone()','a0.length','new int[0][0]','new String[0][0]','new G[1]','rc.r0()','rc.r1()','rc.r1() + "a"','E.X.ordinal()','E.values()','E.X','E.X.getDeclaringClass()','rc','l0.stream()','m0.entrySet()','m0.entrySet().iterator().next()','l0.stream().map(x -> 1)','l0.stream().map(x -> 1).toList()','l0.stream().collect(Collectors.toMap(x -> x, x -> 1))','Stream.of(1, "a").toList()','Arrays.asList(1, 2L)','Arrays.asList(a1)','Arrays.asList(a0)','List.of(a1)','Stream.of(a1)','Collections.max(l1)','Comparator.comparing(String::length)','Function.identity()','app("a", x -> 1)','app(1, x -> null)','app(null, x -> "a")','sup(() -> 1)','sup(() -> null)','sup(() -> new ArrayList<>())','bound(1)','first(l0)','first(null)','first(lst())','pair(1, "a")','pair("a", 1)','arr(1, "a")','arr()','cmp(1)','Optional.of(1).map(x -> "a").get()','Optional.of("a").map(String::length).get()','Optional.of("a").map(x -> null)','l0.iterator()','w','v','fl','(short) 1','1 << 2L','1L << 2','~b1','!b0','i0 == 1',"(char) 1 + 'a'",'1 / 2f','"a" == s0'])
    def ret(s,var=()):
        return pick(['int','String','Object','Integer','long','void','List<String>','boolean','byte','char']) if c(.5) else s.ref(var)
    def body(s,ret): return '{ }' if ret=='void' else '{ return %s; }'%('false' if ret=='boolean' else '0' if ret in PR else 'null')
    def decl(s,m,ab=False):
        mo,st,g,ret,name,ps=m
        return f'  {mo}{st}{g}{ret} {name}({ps}) '+s.body(ret)
    COMMON='''  static <T> T id(T t) { return t; }
  static <T> T make() { return null; }
  static <T> List<T> one(T t) { return null; }
  static <T> T first(List<? extends T> t) { return null; }
  static <A, B> Map<A, B> pair(A a, B b) { return null; }
  static <T extends Comparable<T>> T bound(T t) { return null; }
  static <T> T[] arr(T... t) { return null; }
  static <T> G<T> wrap(T t) { return null; }
  static <T> Optional<T> opt(T t) { return null; }
  static <T> T two(T a, T b) { return null; }
  static <T extends Number> T cmp(T a) { return null; }
  static <T> List<T> lst() { return null; }
  static <T> T sup(Supplier<T> a) { return null; }
  static <T, U> U app(T t, Function<? super T, ? extends U> a) { return null; }
'''
    def members(s,kind,var):
        o=[]; seen=set()
        for _ in range(R.randint(2,7)):
            m=s.callee(pick(s.names),var,static=.25)
            key=(m[4],m[5].count(',')); 
            o.append(s.decl(m))
        return o
    def gm(s):
        s.on='G'; return s.members('class',['T','T','List<T>'])
    def program(s):
        f={}; s.on='Rec'; H='import java.util.*; import java.util.function.*; import java.util.stream.*; import java.util.concurrent.Callable; import java.io.Serializable;'
        if s.qc:
            for q in ('Q0','Q1','Q2'):
                s.on=q; L=[f'package {s.q};',H,f'public class {q}{" extends Q1" if q=="Q0" and c(.4) else ""} {{',f'  {pick(["public","protected",""])} {pick(["static ",""])}{pick(LIB)} fl; public {pick(LIB)} v; public static {pick(LIB+PR)} w;',f'  public {q}() {{ }}',f'  protected {q}({pick(LIB)} a) {{ }}']
                s.own,o=([x for x in LIB],s.own)
                for _ in range(R.randint(2,6)): L.append(s.decl(s.callee(pick(s.names),static=.5,mods=('public ','public ','protected ','','private '))))
                L.append(s.decl(s.callee('st',static=True,mods=('public ',))))
                s.own=o; L.append('}'); f[f'{s.q}/{q}.java']='\n'.join(L)+'\n'
        L=[f'package {s.p};',H]
        if s.qc:
            L.append(f'import {s.q}.*;')
            if c(.6): L.append(f'import static {s.q}.Q1.*;')
            if c(.4): L.append(f'import static {s.q}.Q2.{pick(s.names+["st"])};')
        L+= ['enum E { X, Y; static int st(int i) { return 0; }',' int k(Object o) { return 0; } }',
             'record Rec(String r0, int r1) { ',*(s.decl(s.callee(pick(s.names),static=False)) for _ in range(R.randint(0,2))),'}',
             'sealed interface Sq permits Sa, Sb { }','record Sa() implements Sq { }','record Sb(Object o, G<String> g) implements Sq { }',
             'interface Fa { int fa(String s); }','interface Fb { void fb(Integer s); }','interface Fc<T> { T fc(T s); }',
             'class G<T> {','  T val; T v; G<T> nx;','  G() { }','  G(T t) { }','  T get() { return null; }','  G<T> self() { return null; }','  <U> G<U> of(U u) { return null; }','  <U> U other(Function<T, U> u) { return null; }',
             '  class In<U> { U v; T w; U get() { return null; }','    T out() { return null; }','    In() { }','    In(U u) { }','  }',
             '  In<String> next() { return null; }',*s.gm(),'}']
        for i in s.iface:
            s.on=i; v=['T'] if s.gi[i] else []
            ext=[j for j in s.iface if j<i and c(.4)]
            e=' extends '+', '.join(j+('<%s>'%pick(['String','Integer']+(['T'] if v else [])) if s.gi[j] else '') for j in ext) if ext else ''
            L.append(f'interface {i}{"<T>" if v else ""}{e} {{')
            for _ in range(R.randint(1,3)):
                mo,st,g,ret,name,ps=s.callee(pick(s.names),v,static=.2,mods=('',))
                L.append(f'  {"static " if st else "default " if c(.85) else "private "}{g}{ret} {name}({ps}) {s.body(ret)}')
            L.append('}')
        L.append('class S0 {'); s.on='S0'
        for _ in range(3): L.append(s.decl(s.callee(pick(s.names+['st']),static=True)))
        L.append('}')
        for idx,k in enumerate(s.cls):
            s.on=k; v=['T'] if s.gc[k] else []
            head=f'class {k}{pick(["<T>","<T extends Comparable<T>>","<T>","<T extends Serializable>"]) if v else ""}'
            sup=None
            ta=lambda g:'<%s>'%pick(['String','String','Integer']+(['T']*2 if v else [])) if g else ''
            if idx and c(.75): sup=pick(s.cls[:idx]); head+=f' extends {sup}{ta(s.gc[sup])}'
            elif s.qc and c(.6): head+=' extends Q0'
            im=[j for j in s.iface if c(.35)]
            if c(.15): head='abstract '+head
            if im: head+=' implements '+', '.join(j+ta(s.gi[j]) for j in im)
            L.append(head+' {')
            last=idx==s.nc-1
            L.append(f'  {(lambda m:m+s.ty(var=() if "static" in m else v))(pick(["","static ","protected ","private "]))} fl; {s.ty(var=v)} v; {s.ty()} w;')
            if not last:
                L.append(f'  {k}() {{ }}')
                for _ in range(R.randint(0,2)): L.append(f'  {pick(["","protected ","private ","public "])}{k}({s.callee(k,v,n=pick([1,1,2]))[5]}) {{ }}')
            L+=s.members('class',v)
            L.append(s.decl(s.callee('st',static=True,mods=('',))))
            if last or c(.3): s.tests(L,v); s.nested(L,v,k)
            if not last and c(.4): L.append(f'  {k}(int a, {s.ref(v)} b) {{ this({s.args(1,["a","b"],pick([0,1]))}); }}')
            if sup and c(.5): L.append(f'  {k}(String a, {s.ref(v)} b, int c) {{ super({s.args(1,["a","b"],pick([0,1,1,2]))}); }}')
            L.append('}')
        f[f'{s.p}/A.java']='\n'.join(L)+'\n'
        return f
    P='String s0, int i0, int i1, boolean b0, byte b1, char c0, short sh, List<String> l0, List<Integer> l1, int[] a0, String[] a1, Object o0, Number n0, Integer ig, Long lg, CharSequence cs, Map<String, Integer> m0, %s c0v, %s c1v, G<String> gs, G<Integer> gi, G<?> go, G<? extends Number> gx, %s iv, Rec rc, G<Integer[]> gt'
    def tests(s,L,v):
        L.append('  static final int K = 5; static final byte KB = 5;'); L+=s.COMMON.rstrip().split('\n')
        sg=lambda k,g:k+(pick(['<String>','<Integer>','<?>','']) if g else '')
        par=s.P%(sg('C0',s.gc['C0']),sg('C1',s.gc['C1']),sg('I0',s.gi['I0']))
        names=['f','g']
        for nm in names:
            for _ in range(R.randint(2,5)): L.append(s.decl(s.callee(nm,v)))
        for _ in range(R.randint(6,10)): s.fams(L)
        for i in range(R.randint(60,90)):
            s.on='local'; s.k+=1; st='static ' if c(.15) else ''
            L.append(f'  {st}{pick(["","","<Z> ","<Z extends Number & Comparable<Z>> "])}void t{s.k}({par}) {{')
            L+=['    '+x for x in s.stmts()]
            L.append('  }')
    def ownm(s,name):
        keep=s.sig; s.sig={}; x=s.decl(s.callee(name,static=False)); s.sig=keep; return x
    def nested(s,L,v,k):
        """member classes that inherit, and that hide the methods of the class around them"""
        keep=dict((n,list(l)) for n,l in s.sig.items())
        for i in range(R.randint(1,3)):
            st=pick(['static ','']); g=pick(['','<V>']); ext=pick(['','',f' extends C0{"<String>" if s.gc["C0"] else ""}',' extends G<Integer>',' extends Object',' extends N0' if i else ''])
            L.append(f'  {st}{pick(["","abstract ","private ",""])}class N{i}{g}{ext} {{')
            for _ in range(R.randint(1,4)): L.append('  '+s.ownm(pick(s.names+['f','g','h0'])))
            L.append(f'    N{i}() {{ }}')
            for _ in range(R.randint(0,2)): L.append(f'    N{i}({s.callee("N",[],n=pick([0,1,1]))[5]}) {{ }}')
            s.sig=dict((n,list(l)) for n,l in keep.items())
            par=s.P%('C0','C1','I0')
            for _ in range(R.randint(4,8)):
                s.k+=1; L.append(f'  {pick(["","","static " if st else ""])}void t{s.k}({par}) {{'); 
                b=[s.call(['this'],pick([1,2])) if c(.7) else pick([f'new N{i}({s.args(1,[])});',f'{k}.this.{pick(s.names+["f","g"])}({s.args(1,[])});',f'super.{pick(s.names)}({s.args(1,[])});',f'this.{pick(s.names+["f"])}({s.args(1,[])});',f'new N0({s.args(1,[])}).{pick(s.names+["f"])}({s.args(1,[])});']) for _ in range(pick([1,1,2]))]
                L+=['    '+x for x in b]; L.append('  }')
            L.append('  }')
        L.append('  enum En {'); L.append('    P {'); L.append('  '+s.ownm("m")); L.append(f'  void t{s.k+1}({s.P%("C0","C1","I0")}) {{'); s.k+=1; L.append('    '+s.call([],1)); L.append('  }'); L.append('    }, Q("a"), R(1);')
        L+=['    En() { }','    En(String a) { }','    En(Object a) { }','    En(int a) { }']
        for _ in range(3): L.append('  '+s.ownm(pick(s.names+['f'])))
        L.append('  }')
        s.sig=keep
    def call(s,env,d=None):
        d=pick([1,1,2,2,3]) if d is None else d
        r=R.random()
        if c(.7): return s.sigcall(d-1,env)+';'
        if r<.6: return f'{pick(["f","g"]*3+s.names+["st"])}({s.args(d,env,pick([1,1,1,2]))});'
        if r<.9: return f'{s.recv(d-1,env)}.{pick(s.names+["get","self","of","other"])}({s.args(d-1,env)});'
        return s.new(d,env)+';'
    def inlam(s):
        v=pick(['x','y']); k=s.call([v]*5,1); w=s.odd([]); E=pick([w,s.e(1,[]),pick(['l0','l1','gs','gx','go','a1','rc','1','"a"'])])
        b=pick([f'{{ {k} }}',k.rstrip(';')]); u=pick(['z','u']); k2=s.call([v,u]*3,1)
        return [pick([f'l0.forEach({v} -> {b});',f'l1.stream().filter({v} -> {v} > 1).forEach({v} -> {b});',f'l1.stream().map({v} -> {{ {k} return {v}; }}).toList();',
          f'Optional.of({E}).ifPresent({v} -> {b});',f'Optional.ofNullable({E}).map({v} -> {{ {k} return {w}; }}).ifPresent({u} -> {{ {k2.replace(v,u) if v!=u else k2} }});',f'm0.forEach(({v}, {u}) -> {{ {k2} }});',f'm0.entrySet().forEach({v} -> {{ {s.call([v+".getKey()",v+".getValue()",v]*2,1)} }});',
          f'app({E}, {v} -> {{ {k} return {v}; }});',f'var q = app({E}, {v} -> {v}); {s.call(["q"]*4,1)}',f'var q = sup(() -> {E}); {s.call(["q"]*4,1)}',f'new Thread(() -> {{ {s.call([],1)} }}).start();',f'l0.sort(({v}, {u}) -> {{ {k2} return 0; }});',
          f'for (var q : {pick(["m0.entrySet()","m0.values()","l0.stream().map(x -> x.length()).toList()","arr(%s)"%E,"new ArrayList<>(l1)","Arrays.asList(%s)"%E,"Set.of(%s)"%E])}) {{ {s.call(["q"]*4,1)} }}',
          f'Stream.of({E}).map({v} -> {{ {k} return 1; }}).forEach({u} -> {{ {s.call([u]*4,1)} }});',f'gs.other({v} -> {{ {k} return {v}; }});',f'gx.other({v} -> {{ {k} return {v}; }});',f'go.other({v} -> {{ {k} return {v}; }});',f'var q = gs.other({v} -> {E}); {s.call(["q"]*4,1)}',f'var q = gi.of({E}); {s.call(["q","q.val","q.get()"]*2,1)}',
          f'var q = l0.stream().collect(Collectors.toMap({v} -> {v}, {v} -> {E})); {s.call(["q","q.get(s0)","q.values()"]*2,1)}',f'var q = Stream.of({E}).collect(Collectors.groupingBy({v} -> {v})); {s.call(["q","q.keySet()"]*2,1)}',
          f'Function<String, Object> q = {v} -> {{ {k} return {v}; }};',f'Supplier<G<?>> q = () -> {E}; {s.call(["q","q.get()"]*2,1)}',f'var q = new Object() {{ int in = 1; String m() {{ return ""; }} }}; {s.call(["q.in","q.m()","q"]*2,1)}',
          f'var q = (b0 ? {E} : {w}); {s.call(["q"]*4,1)}',f'var q = new {pick(["int[]","String[]","Object[]","long[]"])}{{}}; {s.call(["q","q[0]","q.length"]*2,1)}',f'char q = 1; final int z = 1; {s.call(["b0 ? q : z","b0 ? z : q","b0 ? b1 : z","q + z","q"]*2,1)}',f'var q = {pick(["l0","l1","List.of(%s)"%E])}.iterator(); while (q.hasNext()) {{ {s.call(["q.next()"]*4,1)} }}'])]
    def stmts(s):
        if c(.3): return s.inlam()
        r=R.random(); d=pick([1,2,2,3]); e=s.e
        if r<.28: return [s.call([])]
        if r<.46: return [f'var q = {s.odd([]) if c(.6) else e(d,[])};',s.call(['q']*3,1),s.call(['q']*3,1)]
        if r<.50: return [f'{s.ty()} q = {e(d,[])};',s.call(['q']*3,1)]
        if r<.56: return [f'for (var q : {pick(["l0","a0","a1","lst()","List.of(1, 2)","m0.keySet()","one(%s)"%e(1,[]),"one(%s)"%s.odd([]),s.odd([]),s.odd([]),e(d,[])])}) {{',s.call(['q']*3,1),'}']
        if r<.70:
            n=pick(['fl','v','w','q']); t=pick(['String','Integer','CharSequence','C0','Rec','G<?>','List<?>'])
            cond=f'o0 instanceof {t} {n}'
            k=R.randrange(10); x=s.call([n]*4,1); jump=pick(['return;','throw new Error();','break o;','{ break o; }','{ for (;;) { break o; } }','{ }','i1 = 1;','{ in: for (;;) { break in; } }'])
            lab='o: ' if 'break o' in jump else pick(['','','o: '])
            if k<3: return [f'{lab}if (!({cond})) {jump}',x]
            if k==3: return [f'if ({cond} && b0) {{',x,'} else {',s.call([n]*4,1),'}']
            if k==4: return [f'if (!({cond}) || b0) {{',x,'} else {',s.call([n]*4,1),'}']
            if k==5: return [f'{lab}while (!({cond})) {jump}',x]
            if k==6: return [f'f(o0 instanceof {t} {n} ? {n} : {e(1,[n])});']
            if k==7: return [f'{lab}for (; !({cond}); i1++) {jump}',x]
            if k==8: return [f'f({cond} && {e(0,[n])} == {n});',x]
            return [f'{lab}do {jump if "return" not in jump else "i1++;"} while (!({cond}));',x]
        if r<.76:
            x=s.call(['q','q','z']*2,1)
            return [f'switch ({pick(["o0","new Sb(null, null)","rc","(Sq) null"])}) {{',pick(['case String q ->','case Sb(var q, var z) ->','case Sb(String q, G<String> z) ->','case Rec(var q, var z) ->','case Rec(String q, int z) when z > 1 ->','case Integer q when q > 1 ->'])+' {',x,'}','default -> { }','}']
        if r<.82:
            m=pick(s.names+['f']); 
            return [f'class L{pick([""," extends C0%s"%("<String>" if s.gc["C0"] else "")," extends G<Integer>"])} {{',s.ownm(m),f'  void z() {{',s.call(['this'],1),'  }','}',s.call(['new L()'],1),'new L().'+pick([m,m,*s.names])+'('+s.args(1,[])+');']
        if r<.87:
            return [f'Object u = new {pick(["Object","C0%s"%("<String>" if s.gc["C0"] else ""),"G<String>","ArrayList<String>"])}() {{',s.ownm(pick(s.names+['f'])),'  void z() {',s.call([],1),'  }','};']
        if r<.91: return [f'try (var q = {pick(["l0.stream()","new java.io.StringReader(s0)","(AutoCloseable) null"])}) {{',s.call(['q']*3,1),'} catch (RuntimeException | java.io.IOException z) {',s.call(['z']*3,1),'} catch (Exception z) { }']
        if r<.96: return [f'{pick(["Runnable","Supplier<Object>","Function<String,Object>","Fa","Fb","Fc<String>","Comparator<String>"])} u = {s.fun(d,[])};']
        return [f'{pick(["i1","o0","s0","ig","c0"])} {pick(["=","=","+="])} {e(d,[])};']
for n in range(count):
    for path,text in Prog(n).program().items():
        p=f'{out}/{path}'; os.makedirs(os.path.dirname(p),exist_ok=True); open(p,'w').write(text)
