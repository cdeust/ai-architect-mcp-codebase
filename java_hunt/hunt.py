#!/usr/bin/env python3
"""hunt.py TEST_BINARY JDK_BIN OUT KIND SEED COUNT: small programs, judged by javac; a certain answer of the engine that differs is a fault."""
import glob, os, shutil, subprocess, sys
here = os.path.dirname(os.path.abspath(__file__))
test, jdk, out, kind, seed, count = sys.argv[1:7]
F = f"{out}/{kind}{seed}"
env = {k: v for k, v in os.environ.items() if k not in ("JAVA_TOOL_OPTIONS", "_JAVA_OPTIONS")}
shutil.rmtree(F, ignore_errors=True)
for it in glob.glob(F + ".*"): os.remove(it)
os.makedirs(F)
def go(cmd, **more): return subprocess.run(cmd, env={**env, **more}, capture_output=True, text=True)
def judge(tag="", **more):
    r = go([jdk + "/java", "-Xss64m", "-XX:ActiveProcessorCount=4", "-Xmx3g", "-cp", out + "/judge", "Judge", F, F + tag + ".javac", F + tag + ".err"], **more)
    if r.returncode: sys.exit("judge failed " + r.stderr[-500:])
def engine(**more):
    r = go([test, "zz::zz"], FUZZ=F, **more)
    if "test result: ok. 1 passed" not in r.stdout: sys.exit("engine failed " + (r.stdout + r.stderr)[-800:])
def compare(**more): return go([sys.executable, here + "/cmp.py", F, "3"], **more).stdout
GENERATORS = {"r": "gen_raw.py", "f": "gen_flow.py"}
if kind in GENERATORS:
    go([sys.executable, here + "/" + GENERATORS[kind], seed, count, F])
    judge(); engine(); print(f"{kind} seed {seed}:", compare())
elif kind == "g":
    go([sys.executable, here + "/gen.py", seed, count, F])
    for _ in range(10):
        judge()
        if not os.path.getsize(F + ".err"): break
        if go([sys.executable, here + "/repair.py", F]).stdout.strip() == "0": break
    engine(); print(f"seed {seed}:", compare())
else:
    go([sys.executable, here + "/gen_api.py", seed, count, F])
    engine(GOT=F + ".none.got")
    for r in "8 9 11 12 17 19 21".split():
        judge("." + r, REL=r); engine(POM=r, GOT=f"{F}.{r}.got")
        for name, got in (("told", r), ("untold", "none")):
            print(f"api seed {seed} release {r} {name}:", compare(GOT=f"{F}.{got}.got", JV=f"{F}.{r}.javac"))
shutil.rmtree(F)
