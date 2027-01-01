# gen_flow.py SEED COUNT DIR : random statements, where the end of one decides the scope of a pattern or the shape of a lambda
import random,sys,os
R=random.Random(int(sys.argv[1])); N=int(sys.argv[2]); D=sys.argv[3]
def S(d,loop,brk,labels,ll,lam):
    """loop: in a loop; brk: a plain break has a target; labels: all around; ll: those of loops"""
    ab=['return;' if not lam else R.choice(['return;','return "";']),'throw new Error();']
    if brk: ab+=['break;']*3
    if loop: ab+=['continue;']*3
    if labels: ab+=[f'break {R.choice(labels)};']*2
    if ll: ab+=[f'continue {R.choice(ll)};']*2
    if d==0 or R.random()<.12: return R.choice(ab+['c = !c;','c = !c;','{ }'])
    r=lambda **k: S(d-1,k.get('loop',loop),k.get('brk',brk),k.get('labels',labels),k.get('ll',ll),lam)
    b=lambda **k: '{ '+' '.join(r(**k) for _ in range(R.choice([0,1,1,1,2])))+' }'
    L={'loop':True,'brk':True}; k=R.randrange(13)
    if k==0: return f'if (c) {r()}'
    if k in(1,2): return f'if (c) {b()} else {r()}'
    if k==3: return f'do {b(**L)} while ({R.choice(["c","true","false","c"])});'
    if k==4: return f'while ({R.choice(["c","true"])}) {b(**L)}'
    if k==5: return f'for (; {R.choice(["","c","true"])}; ) {b(**L)}'
    if k==6: return b()
    if k==7: return f'try {b()} finally {b()}'
    if k==8: return f'try {b()} catch (Error e{d}) {b()}'+(f' finally {b()}' if R.random()<.3 else '')
    if k in(9,10):
        n=f'l{len(labels)}'
        if R.random()<.6:
            K=dict(L,labels=labels+[n],ll=ll+[n]); return f'{n}: '+R.choice([f'do {b(**K)} while ({R.choice(["c","true","false"])});',f'while (c) {b(**K)}',f'while (true) {b(**K)}',f'for (;;) {b(**K)}'])
        return f'{n}: '+R.choice([b(labels=labels+[n]),f'if (c) {b(labels=labels+[n])} else {b(labels=labels+[n])}'])
    if k==11:
        a=' '.join(f'{x}: {" ".join(r(brk=True) for _ in range(R.choice([0,1,1])))}' for x in ['case 1','case 2']+(['default'] if R.random()<.7 else [])); return f'switch (i) {{ {a} }}'
    a=' '.join(f'{x} -> {b(brk=True)}' for x in ['case 1','case 2']+(['default'] if R.random()<.7 else [])); return f'switch (i) {{ {a} }}'
for n in range(N):
    d=R.choice([1,2,2,3,3,4]); k=R.randrange(5)
    L=['package p;','class A {','  Integer s; boolean c; int i;','  static void pick(String x) { }','  static void pick(Integer x) { }','  interface J { void r() throws Exception; }','  interface G { String g() throws Exception; }','  static void go(J x) { }','  static void go(G x) { }']
    if k<2: L+=['  void t(Object o) {',f'    if (!(o instanceof String s)) {S(d,0,0,[],[],0)}','    pick(s);','  }']
    elif k==2: L+=['  void t(Object o) {',f'    if (o instanceof String s) {{ }} else {S(d,0,0,[],[],0)}','    pick(s);','  }']
    elif k==3: L+=['  void t(Object o) {','    a0: for (;;) {',f'      if (!(o instanceof String s)) {S(d,1,1,["a0"],["a0"],0)}','      pick(s);','    }','  }']
    else: L+=['  void t(Object o) {',f'    go(() -> {{ {S(d,0,0,[],[],1)} {S(1,0,0,[],[],1)} }});','  }']
    if R.random()<.3 and k<2: L[10:12]=[f'    while (!(o instanceof String s)) {{ {S(d,1,1,[],[],0)} }}','    pick(s);']
    L+=['}']; p=f'{D}/p{n}'; os.makedirs(p); open(p+'/A.java','w').write('\n'.join(L)+'\n')
