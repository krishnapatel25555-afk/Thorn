#!/usr/bin/env python3
"""Thorn #24 reproducible control runner for Linux/GCC. Use fresh paths only. See README."""
if not __debug__:
    raise RuntimeError("Assertions are required. Run Python without -O.")
from pathlib import Path
from hashlib import sha256
from time import sleep
from http.client import HTTPConnection
import argparse, fcntl, json, os, platform, random, select, shutil
import subprocess as sp
import sys, tempfile

PIN = "5b7c26c3a006044eb728f9a1cd16f23eb1cc3f8b"
parser = argparse.ArgumentParser()
parser.add_argument("repo", type=Path)
parser.add_argument("stage", choices="prepare verify runtime edits trace".split())
parser.add_argument("--out", required=True, type=Path)
parser.add_argument("--work", required=True, type=Path)
parser.add_argument("--lock", type=Path, default=Path("/tmp/thorn-shared-timing.lock"))
args=parser.parse_args()
T=args.repo.resolve()
R=args.out.resolve()
W=args.work.resolve()
S=Path(__file__).resolve().parent
M=W/"meter"
B=T/"target/release/thorn"
tasks={"spiral":11,"log-analyzer":15,"shortest-path":20}
P=T/"docs/decisions/data/phase4"
assert __debug__ and sys.platform=="linux" and not set(T.parts) & {".."}
assert sp.check_output(["git","rev-parse","HEAD"],cwd=T,text=True).strip()==PIN
assert not sp.check_output(["git","status","--porcelain","--untracked-files=no"],cwd=T)
assert B.is_file() and " " not in str(W)
if args.stage=="prepare":
    if any(p.exists() and any(p.iterdir()) for p in (W,R)):
        raise RuntimeError("Use a fresh empty work and output directory for prepare.")
    W.mkdir(parents=True,exist_ok=True)
    R.mkdir(parents=True,exist_ok=True)
    (W/"projects").mkdir(exist_ok=True)
    (W/"bin").mkdir(exist_ok=True)
    (W/"src").mkdir(exist_ok=True)
    (R/"profiles").mkdir(exist_ok=True)
base={k:v for k,v in os.environ.items() if not k.startswith(("THORN_","GCC_"))}
base.update(LC_ALL="C",THORN_CC="gcc",THORN_CACHE=str(W/"v0-cache"),SERIAL_LOCK=str(W/"serial.lock"))
def normalize(s):
    return str(s).replace(str(T),"$REPO").replace(str(W),"$WORK").replace(str(S),"$SCRIPTS").replace(str(R),"$OUT")
def dump(name,obj):
    (R/name).write_text(normalize(json.dumps(obj,indent=2,sort_keys=True))+"\n")
def record(name,obj):
    with (R/name).open("a") as f:
        f.write(normalize(json.dumps(obj,sort_keys=True,separators=(",",":")))+"\n")
def digest(b):
    return sha256(b).hexdigest()
def sha(p):
    return digest(p.read_bytes())
def run(cmd,cwd=T,env=base,allow=False,stdin=None):
    p=sp.run(cmd,cwd=cwd,env=env,stdout=sp.PIPE,stderr=sp.PIPE,stdin=stdin,timeout=180)
    if p.returncode and not allow:
        raise RuntimeError((cmd,p.returncode,p.stdout[-500:],p.stderr[-1500:]))
    return p
def measure(cmd,cwd=T,env=base,stdin=None,tree=False,allow=False):
    p=run([M,"--tree" if tree else "--time",*cmd],cwd,env,allow,stdin)
    err,marker,m=p.stderr.rpartition(b"\nMETER ")
    assert marker and len(m.split())==7, (cmd,p.stderr[-2000:])
    start,end,rss,peak,samples,user,sys=map(int,m.split())
    return dict(start_ns=start,wall_ms=(end-start)*1e-6,usr_ms=user/1000,sys_ms=sys/1000,
                maxrss_kib=rss,tree_kib=peak,samples=samples,rc=p.returncode,
                stdout_sha256=digest(p.stdout),stderr_sha256=digest(err)),p.stdout,err
def root(name):
    return T/"bench/tasks"/("%02d-%s"%(tasks[name],name))
def task(name,i,ext):
    return root(name)/"tests"/(str(i)+"."+ext)
def variants(name):
    frozen=root(name)/"sol.th"
    matched=P/(name+".th")
    a=frozen.read_text(); b=matched.read_text()
    result={"frozen":frozen,"matched":matched,"rust":root(name)/"sol.rs","cpp":root(name)/"sol.cpp"}
    def variant(key,text):
        p=W/"src"/(name+"-"+key+".th")
        if args.stage=="prepare":
            p.write_text(text)
            (R/"controls").mkdir(exist_ok=True)
            (R/"controls"/p.name).write_text(text)
        assert p.read_text()==text
        result[key]=p
    if name=="spiral":
        result["view-off"]=frozen
    elif name=="shortest-path":
        # Factor the search strategy and source-result cache independently.
        variant("relax-only",a[:a.index("dj(s)=")]+b[b.index("dj(s)="):b.index("p=2+3*m")]+a[a.index("p=2+3*m"):])
        variant("uncached-only",a[:a.index("p=2+3*m")]+b[b.index("p=2+3*m"):])
    else:
        # Factor intact messages vs split/join and fixed counters vs maps.
        variant("intact-only",'''c={};h={};e={}
for l in stdin.lines:
 rest=l[20:]
 i=rest.find(" ")
 k=rest[:i]
 c[k]+=1
 h[l[11:13]]+=1
 if k=="ERROR":e[rest[i+1:]]+=1
'''+a[a.index("for x in"):])
        variant("lists-only",b[:b.index(" rest=")]+''' p=l.split(" ")
 k=levels.find(p[1])
 c[k]+=1
 h[int(p[0][11:13])]+=1
 if k==0:e[p[2:].join(" ")]+=1
'''+b[b.index("for i,x"):])
    return result
def prep():
    cc=["gcc","-std=gnu11","-O2","-Wall","-Wextra","-Werror",S/"meter.c","-o",M]
    run(cc)
    assert (M.stat().st_mode&0o111)
    a=measure(["true"])[0]
    b=measure([sys.executable,"-c","x=bytearray(64*1024**2)"])[0]
    c=measure([sys.executable,"-c","import subprocess; subprocess.run(['python3','-c','import time;x=bytearray(32*1024**2);time.sleep(.06)'])"],tree=True)[0]
    assert a["maxrss_kib"]<4096 and b["maxrss_kib"]>=65536 and c["tree_kib"]>32768,(a,b,c)
    versions={f:run([f,"--version"]).stdout.decode().splitlines()[0] for f in ["gcc","g++","rustc","cargo","ld","gcov","git",B.as_posix()]}
    cpu=next(l.split(":")[1].strip() for l in Path("/proc/cpuinfo").read_text().splitlines() if l.startswith("model name"))
    manifest=json.loads((T/"bench/large-fixtures.json").read_text())
    for loc,d in manifest["files"].items(): assert sha(T/loc)==d
    dump("machine.json",dict(revision=PIN,platform=platform.platform(),cpu=cpu,cpus=sorted(os.sched_getaffinity(0)),
        python=platform.python_version(),versions=versions,meter_build=list(map(str,cc)),meter_test=[a,b,c],
        thorn_sha256=sha(B),tools={f:sha(Path(shutil.which(f))) for f in ["gcc","g++","ld","rustc"]},
        rust_full=run(["rustc","-vV"]).stdout.decode(),fixtures_manifest=sha(T/"bench/large-fixtures.json"),
        fixtures_verified=len(manifest["files"])))
    for name in tasks:
        for key,src in variants(name).items():
            exe=W/"bin"/(name+"-"+key)
            env=dict(base)
            if key=="rust": cmd=["rustc","--edition","2021","-C","opt-level=3","-o",exe,src]
            elif key=="cpp": cmd=["g++","-O2","-std=c++17","-o",exe,src]
            else:
                if key=="view-off": env["THORN_CC"]="gcc -DTHORN_NO_RECT_VIEW"
                cmd=[B,"build",src,"-o",exe]
            run(cmd,env=env)
            record("programs.jsonl",dict(name=name,key=key,source=str(src),source_sha256=sha(src),exe_sha256=sha(exe),cmd=list(map(str,cmd)),cc=env["THORN_CC"]))
            for i in [1,2,3]:
                inp=task(name,i,"in")
                with inp.open("rb") as f: p=run([exe],stdin=f)
                assert not p.stderr and p.stdout==task(name,i,"out").read_bytes(),(name,key,i,p.stdout[:160],p.stderr[:160])
                record("fixtures.jsonl",dict(name=name,key=key,input=i,input_sha256=sha(inp),actual_sha256=digest(p.stdout),expected_sha256=sha(task(name,i,"out"))))
            print(name,key,"passed",flush=True)
    (R/"replay.log").write_bytes(run([sys.executable,P/"verify.py",B]).stdout)
def load():
    numbers=[int(x) for x in Path("/proc/stat").read_text().splitlines()[0].split()[1:9]]
    return sum(numbers),numbers[3]+numbers[4],numbers[7]
def busy(before):
    now=load(); all_ticks=max(now[0]-before[0],1)
    return dict(system_busy_pct=round(100*(1-(now[1]-before[1])/all_ticks),2),steal_pct=round(100*(now[2]-before[2])/all_ticks,2))
def idle():
    for _ in range(30):
        stamp=load(); sleep(.45); z=busy(stamp)
        if z["system_busy_pct"]<5: return z
    raise RuntimeError("Host busy, rerun in a quiet window.")
def runtime():
    rand=random.Random(240322)
    cases=[(name,key) for name in tasks for key in variants(name)]
    for block in range(13):
        rand.shuffle(cases)
        status=idle() if block%4==0 else None
        start=load()
        for name,key in cases:
            exe=W/"bin"/(name+"-"+key)
            inp=task(name,3,"in")
            with inp.open("rb") as f:
                z,out,err=measure([exe],stdin=f)
            assert not err and out==task(name,3,"out").read_bytes(),(name,key)
            record("runtime.jsonl",dict(name=name,key=key,block=block,**z))
        record("load.jsonl",dict(stage=args.stage,block=block,before=status,during=busy(start)))
        print("runtime block",block,flush=True)

def prepare_profiles():
    import gzip
    for name in tasks:
        for key in ["frozen","matched"]+(["view-off"] if name=="spiral" else []):
            src=variants(name)[key]
            wd=W/"profiles"/(name+"-"+key)
            wd.mkdir(parents=True,exist_ok=True)
            text=run([B,"emit-c",src]).stdout.decode()
            (wd/"source.c").write_text(text)
            options=["-std=gnu11","-w","-ffp-contract=off"]+(["-DTHORN_NO_RECT_VIEW"] if key=="view-off" else [])
            # Counts are from a separate explicitly unoptimized coverage build, never timed.
            gc=["gcc",*options,"-O0","--coverage","source.c","-o","cov","-lm"]
            run(gc,cwd=wd)
            with task(name,3,"in").open("rb") as f: q=run([wd/"cov"],cwd=wd,stdin=f)
            assert q.stdout==task(name,3,"out").read_bytes() and not q.stderr
            run(["gcov","-j","cov-source.gcno"],cwd=wd)
            data=json.loads(gzip.decompress(next(wd.glob("*.gcov.json.gz")).read_bytes()))
            data.pop("current_working_directory",None)
            data["files"]=[f for f in data["files"] if f["file"]=="source.c"]
            assert len(data["files"])==1
            file=data["files"][0]
            counts={row["name"]:row["execution_count"] for row in file["functions"] if row["execution_count"]}
            lines={row["line_number"]:row["count"] for row in file["lines"]}
            interesting={str(n):[lines.get(n),line.strip()] for n,line in enumerate(text.splitlines(),1)
                if any(w in line for w in ("Str owned = rt_piece","rv_dst->data[rv_dst->len++]","slot_span_T","= transpose_T",
                    "hp_push_","hp_pop_","= rt_stdin_take","rt_stdin_next_line(&","if (RT_UNLIKELY(h->wide))",
                    "heap->wide","= rt_next_ws","->data[t9].f0","= hp_pop_","= rt_find_byte","rt_stdin_next_line("))}
            dump("profiles/"+wd.name+"-counts.json",dict(functions=counts,selected_lines=interesting))
            (R/"profiles"/(wd.name+".gcov.json.gz")).write_bytes(gzip.compress(json.dumps(data,separators=(",",":")).encode(),mtime=0))
            # Exact phase boundaries; at most six clocks per process. These are separately
            # instrumented monolithic generated-C builds, not timings of the shipping split path.
            before,cut,after=text.partition("static void thorn_main(void) {")
            assert cut
            def place(label,needle,kind=False):
                nonlocal after
                i=after.index(needle)
                i=after.index("\n",i)+1 if kind else after.rindex("\n",0,i)+1
                after=after[:i]+'    STAMP("'+label+'");\n'+after[i:]
            if name=="spiral":
                place("read","t0 = rt_stdin_take();",True)
                place("split","release_str(t0);",True)
                place("shape","int64_t rv_rows =" if key!="matched" else "*&v5_top = INT64_C")
                place("walk","= str_char(32);")
            elif name=="shortest-path":
                place("read","t0 = rt_stdin_take();",True)
                place("parse","release_str(t0);",True)
                place("graph","*&v6_p = rt_add")
            else:
                place("scan","t23 = alloc_T15(4);" if key=="frozen" else "t23 = retain_T6(v0_levels);")
            after=after.replace("    thorn_main();",'    STAMP("start");\n    thorn_main();')
            after=after.replace("    rt_finish();",'    rt_finish();\n    STAMP("finish");\n    for (int k=1;k<sample;k++) fprintf(stderr,"%s %lld\\n",labels[k],stamps[k]-stamps[k-1]);')
            assert 'STAMP("start")' in after and 'STAMP("finish")' in after
            timing=before+'''
#include <time.h>
static long long stamps[12];
static const char *labels[12];
static int sample;
static void STAMP(const char *key) {
    struct timespec ts; clock_gettime(CLOCK_MONOTONIC,&ts);
    labels[sample]=key;
    stamps[sample++]=(long long)ts.tv_sec * 1000000000 + ts.tv_nsec;
}
'''+cut+after
            (wd/"timing.c").write_text(timing)
            cc=["gcc",*options,"-O2","timing.c","-o","profile","-lm"]
            run(cc,cwd=wd)
            record("probes.jsonl",dict(name=name,key=key,th_sha256=sha(src),raw_c_sha256=sha(wd/"source.c"),timed_c_sha256=sha(wd/"timing.c"),coverage=gc,timed=cc,coverage_output=digest(q.stdout)))
            print(name,key,"profile ready",flush=True)
def profile_run():
    rand=random.Random(240411)
    cases=list(sorted((W/"profiles").iterdir()))
    assert len(cases)==7
    for block in range(9):
        rand.shuffle(cases)
        status=idle() if block%4==0 else None
        start=load()
        for case in cases:
            name=next(n for n in tasks if case.name.startswith(n+"-"))
            with task(name,3,"in").open("rb") as f: m,out,err=measure([case/"profile"],stdin=f)
            assert out==task(name,3,"out").read_bytes() and err
            phases={k:int(v)*1e-6 for k,v in (line.split() for line in err.decode().splitlines())}
            record("native.jsonl",dict(name=name,key=case.name[len(name)+1:],block=block,stages_ms=phases,**m))
        record("load.jsonl",dict(stage="native",block=block,before=status,during=busy(start)))

APPS=("laps","pitwall")
STEPS=("first","warm","noop","leaf","bad-api","signature")
DIAMOND=("first","generic","bad-generic")
def change(s,a,b):
    assert s.count(a)==1,(a,s)
    return s.replace(a,b)
def setup(work,name):
    if name=="diamond":
        project=work/"diamond"
        (project/"src").mkdir(parents=True)
        (project/"thorn.toml").write_text('[package]\nname = "diamond"\nversion = "0.1.0"\nedition = "v1"\n')
        for f,text in {
            "main":"use a\nuse b\nprint(a.x,b.y)\n",
            "a":"use shared\nx=shared.identity(3)\n",
            "b":'use shared\ny=shared.identity("car")\n',
            "shared":'init()=\n print("init")\n 0\nz=init()\nidentity(x)=x\n',
        }.items(): (project/"src"/(f+".th")).write_text(text)
    else:
        project=shutil.copytree(T/"examples"/name, work/name, ignore=shutil.ignore_patterns("target"))
    return project
def edit(project,name,step):
    if step in ["first","warm","noop"]: return
    src=project/"src"
    def swap(path,a,b):
        p=src/path
        p.write_text(change(p.read_text(),a,b))
    if name=="diamond":
        if step=="generic": swap("shared.th","identity(x)=x\n","identity(x)=x+x\n")
        else: swap("shared.th","identity(x)=x+x\n","identity(x)=x.no_such_field\n")
    elif name=="laps":
        if step=="leaf": swap("timing.th"," Row(name,n,t)\n"," Row(name,n,t+7)\n")
        elif step=="bad-api":
            swap("timing.th","report(text:str,file:str)","report(text:str,file:str,prefix:str)")
            swap("timing.th","json.quote(file)","json.quote(prefix+file)")
        else: swap("main.th","path.name(p))?",'path.name(p),"A:")?')
    else:
        if step=="leaf": swap("app.th",'ms=int(data["ms"]?.raw)?','ms=int(data["ms"]?.raw)?+7')
        elif step=="bad-api":
            swap("app.th","route(r:http.Request)","route(r:http.Request,ready:str)")
            swap("app.th",'"text/plain","ready"','"text/plain",ready')
        else:
            swap("main.th","use app\n",'use app\nhandler(r:http.Request):http.Response=app.route(r,"ready-v2")\n')
            swap("main.th","http.serve_one(app.route)?","http.serve_one(handler)?")
def validate(project,name,step,env):
    exe=project/"target"/name
    delta=7 if step in ("leaf","signature") else 0
    if name=="diamond":
        p=run([exe],project,env)
        assert p.stdout==(b"init\n6 carcar\n" if step=="generic" else b"init\n3 car\n") and not p.stderr
        return dict(out=p.stdout.decode(),rc=p.returncode)
    if name=="laps":
        p=run([exe,"fixtures/laps.csv"],project,env)
        expected={"file":("A:" if step=="signature" else "")+"laps.csv","results":[
          {"car":"Vega","laps":3,"best_ms":71425+delta,"mean_ms":72248+delta},
          {"car":"Comet","laps":3,"best_ms":72190+delta,"mean_ms":72553+delta}]}
        assert p.stdout==json.dumps(expected,separators=(",",":")).encode()+b"\n" and not p.stderr,(p.stdout,expected)
        return dict(out=p.stdout.decode(),rc=p.returncode)
    ready=b"ready-v2" if step=="signature" else b"ready"
    req=[("GET","/health",b"",200,"text/plain",ready),
         ("POST","/laps",b'{"car":"Vega","ms":71425}',201,"application/json",b'{"car":"Vega","ms":'+str(71425+delta).encode()+b'}'),
         ("GET","/missing",b"",404,"text/plain",b"not found"),
         ("POST","/laps",b'{"car":""}',400,"text/plain",b"invalid lap")]
    results=[]
    with sp.Popen([exe,"0",str(len(req))],stdout=sp.PIPE,stderr=sp.PIPE,cwd=project,env=env) as child:
        try:
            assert select.select([child.stdout],[],[],10)[0]
            line=child.stdout.readline()
            assert line.strip().isdigit(),(line,child.stderr.read(1024))
            port=int(line)
            for verb,path,body,code,mime,payload in req:
                c=HTTPConnection("127.0.0.1",port,timeout=5)
                try:
                    c.request(verb,path,body,{"Content-Type":"application/json","Connection":"close"})
                    resp=c.getresponse()
                    actual=[resp.status,resp.getheader("Content-Type"),resp.getheader("Content-Length"),resp.read().decode()]
                    assert actual==[code,mime,str(len(payload)),payload.decode()],actual
                    results.append(actual)
                finally: c.close()
            out,err=child.communicate(timeout=5)
            assert not child.returncode and not out and not err,(child.returncode,out,err)
        finally:
            if child.poll() is None: child.kill()
    return dict(responses=results,rc=child.returncode)
def sha_project(project):
    h=sha256()
    for f in [project/"thorn.toml",*sorted((project/"src").glob("*.th"))]:
        h.update(f.name.encode()+b"\0"+f.read_bytes()+b"\0")
    return h.hexdigest()
def trace_events(file):
    if not file.exists(): return []
    events=[]
    for ln in file.read_text().splitlines():
        k,u,a,b,r,rc=ln.split()
        assert not int(rc),(file,ln)
        events.append(dict(stage=k,unit=u,start_ns=int(a),end_ns=int(b),rss_kib=int(r)))
    return sorted(events,key=lambda r:r["start_ns"])
def project_run(name,mode,block,series):
    with tempfile.TemporaryDirectory(dir=W/"projects") as t:
        work=Path(t)
        project=setup(work,name)
        cache=work/"cache"
        env=dict(base,THORN_CACHE=str(cache),THORN_CC="gcc" if mode=="release" else str(M)+" --"+mode)
        for step in DIAMOND if name=="diamond" else STEPS:
            if step=="warm":
                # Drop only this throwaway trial's set of output paths and program-cache hits
                # by moving them aside, preserving its runtime object and GCC header.
                (cache/"build-v2").rename(work/"saved")
                (project/"target").rename(work/"saved-target")
            edit(project,name,step)
            negative=step.startswith("bad-")
            check=[B,"check","--diagnostic-format=json"]
            build=[B,"build"]
            events=work/(step+".trace")
            env["TRACE"]=str(events)
            snapshot=sha_project(project)
            cm,cout,cerr=measure(check,project,env,allow=negative)
            assert not cerr and bool(json.loads(cout)["diagnostics"])==negative,(name,step,cout,cerr)
            assert bool(cm["rc"])==negative
            assert not events.exists(),(name,step,"C work in check")
            z,out,err=measure(build,project,env,tree=series=="memory",allow=negative)
            assert bool(z["rc"])==negative and bool(err)==negative,(name,step,out,err)
            result=None if negative else validate(project,name,step,env)
            row=dict(name=name,mode=mode,step=step,block=block,source=snapshot,check=cm,build=z,result=result)
            if series=="trace":
                row["events"]=trace_events(events)
                assert bool(row["events"])==(not negative and not (step=="noop" and name!="pitwall")),(name,step,row)
            if series=="clean":
                # Same sources at the same path, independent empty output and cache.
                target=project/"target"
                saved=work/("saved-"+step)
                if target.exists(): target.rename(saved)
                fresh=dict(env,THORN_CACHE=str(work/("clean-"+step)))
                c=run(check,project,fresh,allow=negative)
                q=run(build,project,fresh,allow=negative)
                assert (cm["rc"],cout,cerr)==(c.returncode,c.stdout,c.stderr)
                assert (z["rc"],out,err)==(q.returncode,q.stdout,q.stderr)
                fresult=None if negative else validate(project,name,step,fresh)
                assert result==fresult,(name,step,result,fresult)
                if target.exists(): target.rename(work/("cold-"+step))
                if saved.exists(): saved.rename(target)
                # Save normalized diagnostics after the exact raw-byte comparison.
                row["diagnostics"]=json.loads(cout.decode().replace(str(work),"$TEST"))
                row["build_stderr"]=err.decode().replace(str(work),"$TEST")
                row["fresh_matches"]=True
            assert snapshot==sha_project(project)
            record(series+".jsonl",row)
        print(series,name,mode,block,flush=True)
def verify():
    prepare_profiles()
    for name in [*APPS,"diamond"]:
        project_run(name,"release",0,"clean")
def edits():
    rand=random.Random(241217)
    cases=[("laps","release"),("laps","serial"),("laps","debug"),
           ("pitwall","release"),("pitwall","debug"),("diamond","release")]
    for block in range(7):
        rand.shuffle(cases)
        status=idle()
        before=load()
        for name,mode in cases: project_run(name,mode,block,"edits")
        record("load.jsonl",dict(stage=args.stage,block=block,before=status,during=busy(before)))
def trace():
    for block in range(3):
        status=idle(); before=load()
        for name in APPS:
            project_run(name,"trace",block,"trace")
            project_run(name,"release",block,"memory")
        record("load.jsonl",dict(stage=args.stage,block=block,before=status,during=busy(before)))

target = {"prepare":"programs","verify":"probes","runtime":"runtime","edits":"edits","trace":"trace"}[args.stage]
if (R/(target+".jsonl")).exists():
    raise RuntimeError("Do not append to a prior trial. Select fresh directories and run once in order.")
if args.stage=="prepare": prep()
elif args.stage=="verify": verify()
else:
    with args.lock.open("a") as lock:
        fcntl.flock(lock,fcntl.LOCK_EX)
        if args.stage=="runtime":
            runtime()
            profile_run()
        elif args.stage=="edits": edits()
        elif args.stage=="trace": trace()
