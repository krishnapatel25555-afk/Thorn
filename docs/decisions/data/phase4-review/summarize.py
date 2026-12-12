#!/usr/bin/env python3
"""Validate Thorn #24 receipts against the pinned checkout and compute medians from the raw rows."""
from collections import defaultdict
if not __debug__:
    raise RuntimeError("Assertions are required. Run Python without -O.")
from pathlib import Path
import gzip, hashlib, json, statistics, subprocess, sys
T,R=map(lambda p: Path(p).resolve(),sys.argv[1:])
pin="5b7c26c3a006044eb728f9a1cd16f23eb1cc3f8b"
assert __debug__ and subprocess.check_output(["git","rev-parse","HEAD"],cwd=T,text=True).strip()==pin
machine=json.loads((R/"machine.json").read_text())
assert machine["revision"]==pin
manifest=T/"bench/large-fixtures.json"
assert machine["fixtures_manifest"]==hashlib.sha256(manifest.read_bytes()).hexdigest()
files=json.loads(manifest.read_text())["files"]
assert len(files)==machine["fixtures_verified"]==44
for file,digest in files.items():
    assert hashlib.sha256((T/file).read_bytes()).hexdigest()==digest
def sha(b): return hashlib.sha256(b).hexdigest()
def read(name,n):
    rows=list(map(json.loads,(R/(name+".jsonl")).read_text().splitlines()))
    assert len(rows)==n,(name,len(rows),n)
    return rows
def group(rows,*cols):
    d=defaultdict(list)
    for r in rows:d[tuple(r[c] for c in cols)].append(r)
    return d
def med(items): return round(statistics.median(items),3)
def spans(items):
    """Measure union of possibly overlapping intervals, never sum parallel wall times."""
    lo=hi=total=0
    for left,right in sorted(items):
        assert left<=right
        if left>hi: lo=left
        else: lo=hi
        if hi<right: total+=right-lo; hi=right
    return total*1e-6
def sample(rows,n):
    assert sorted(r["block"] for r in rows)==list(range(n))
    return sorted(rows,key=lambda r:r["block"])
programs={(r["name"],r["key"]):r for r in read("programs",17)}
assert len(programs)==17
tasks={"spiral":11,"log-analyzer":15,"shortest-path":20}
sources={}
for (name,key),r in programs.items():
    if r["source"].startswith("$REPO/"):
        assert sha((T/r["source"][6:]).read_bytes())==r["source_sha256"]
    else:
        assert r["source"].startswith("$WORK/src/")
        assert sha((R/"controls"/Path(r["source"]).name).read_bytes())==r["source_sha256"]
    sources[name,key]=r["source_sha256"]
outputs={}
for tok,rows in group(read("fixtures",51),"name","key").items():
    assert sorted(a["input"] for a in rows)==[1,2,3] and tok in programs
    name=tok[0]
    root=T/"bench/tasks"/("%02d-%s"%(tasks[name],name))/"tests"
    for r in rows:
        path=root/str(r["input"])
        assert r["actual_sha256"]==r["expected_sha256"]==sha(path.with_suffix(".out").read_bytes())
        assert r["input_sha256"]==sha(path.with_suffix(".in").read_bytes())
        if r["input"]==3: outputs[tok]=r["expected_sha256"]
assert outputs.keys()==programs.keys()
meta={"pin":pin,"runtime":{},"native":{},"edits":{},"trace":{},"memory":{},"paired":{},"quality":{}}
probes=read("probes",7)
for q in probes:
    name,key=q["name"],q["key"]
    assert q["th_sha256"]==sources[name,key] and q["coverage_output"]==outputs[name,key]
    gcov=json.loads(gzip.decompress((R/"profiles"/(name+"-"+key+".gcov.json.gz")).read_bytes()))
    fn={x["name"]:x["execution_count"] for x in gcov["files"][0]["functions"] if x["execution_count"]}
    saved=json.loads((R/"profiles"/(name+"-"+key+"-counts.json")).read_text())
    assert fn==saved["functions"]
    def count(prefix):return sum(v for f,v in fn.items() if f.startswith(prefix))
    if name=="shortest-path":assert count("hp_push_")==count("hp_pop_")==count("hp_decode_")==(1999860 if key=="frozen" else 797838)
    if name=="spiral":
        if key=="view-off":assert count("transpose_")>0
        elif key=="frozen":assert not count("transpose_") and any(n==90000 and "rv_dst->data" in text for n,text in saved["selected_lines"].values())
    if name=="log-analyzer" and key=="frozen":assert count("slot_span_")==426785 and fn["rt_piece"]==36
runtime=group(read("runtime",221),"name","key")
assert runtime.keys()==programs.keys()
for tok,rows in sorted(runtime.items()):
    rows=sample(rows,13)
    for row in rows: assert row["rc"]==0 and row["stdout_sha256"]==outputs[tok] and row["stderr_sha256"]==sha(b"")
    key="/".join(tok)
    meta["runtime"][key]={"wall_ms":med([r["wall_ms"] for r in rows]),
                         "range_ms":[round(f(r["wall_ms"] for r in rows),3) for f in (min,max)],
                         "rss_kib":med([r["maxrss_kib"] for r in rows])}
    ref=sample(runtime[tok[0],"frozen"],13)
    if tok[1]!="frozen":
        ratios=[r["wall_ms"]/b["wall_ms"] for r,b in zip(rows,ref)]
        meta["runtime"][key].update(paired_to_frozen=med(ratios),faster_blocks=sum(x<1 for x in ratios))
for tok,rows in sorted(group(read("native",63),"name","key").items()):
    rows=sample(rows,9)
    for row in rows: assert row["rc"]==0 and row["stdout_sha256"]==outputs[tok]
    meta["native"]["/".join(tok)]={k:med([r["stages_ms"][k] for r in rows]) for k in rows[0]["stages_ms"]}
clean={(d["name"],d["step"]):d for d in read("clean",15)}
assert len(clean)==15 and all(d["fresh_matches"] for d in clean.values())
def checked(source,count,reps):
    values=group(read(source,count),"name","mode","step")
    for tok,rows in values.items():
        values[tok]=sample(rows,reps)
        for r in rows:
            ref=clean[tok[0],tok[2]]
            assert r["result"]==ref["result"] and r["source"]==ref["source"]
            assert all(r[k]["rc"]==ref[k]["rc"]==int(tok[2].startswith("bad-")) for k in ["check","build"])
    return values
edits=checked("edits",231,7)
for tok,rows in edits.items():
    wall=[r["build"]["wall_ms"] for r in rows]
    meta["edits"]["/".join(tok)]={"wall_ms":med(wall),"range_ms":[round(min(wall),3),round(max(wall),3)],
        "check_ms":med([r["check"]["wall_ms"] for r in rows]),
        "largest_kib":med([r["build"]["maxrss_kib"] for r in rows])}
    if tok[1]!="release":
        base=edits[tok[0],"release",tok[2]]
        ratios=[r["build"]["wall_ms"]/b["build"]["wall_ms"] for r,b in zip(rows,base)]
        meta["paired"]["/".join(tok)]=dict(ratio_to_release=med(ratios),faster_blocks=sum(x<1 for x in ratios))
for tok,rows in checked("memory",36,3).items():
    assert all(r["build"]["samples"]>0 for r in rows)
    meta["memory"][tok[0]+"/"+tok[2]]={"sampled_tree_kib":med([r["build"]["tree_kib"] for r in rows]),
        "largest_kib":med([r["build"]["maxrss_kib"] for r in rows])}
def intervals(e,types):
    return spans([(v["start_ns"],v["end_ns"]) for v in e if v["stage"] in types])
for tok,rows in checked("trace",36,3).items():
    d=defaultdict(list); units=set()
    for row in rows:
        events=row["events"]
        driver=intervals(events,["driver"])
        native=intervals(events,["cc1","as"])
        link=intervals(events,["collect2"])
        total=row["build"]["wall_ms"]
        assert 0<=driver<=total and native<=driver and link<=driver
        # The last filename in cc1's args may be the output, not the input.
        # Use the enclosing driver calls for split files; one host GCC command
        # compiles two units serially in the order program.c, host.c.
        cc=[e for e in events if e["stage"]=="cc1"]
        drivers=[e for e in events if e["stage"]=="driver"]
        labels=[]
        if cc and tok[0]=="laps":
            for unit in ["helper","program"]:
                x=[e for e in drivers if e["unit"]==unit]
                assert len(x)==1
                labels.append(unit)
                d[unit+"_driver_ms"].append(intervals(x,["driver"]))
            if tok[2]=="first":
                # Before Laps, the driver does cc1(runtime), version, cc1(header).
                assert len(cc)==4 and cc[1]["end_ns"]<cc[2]["start_ns"]
                labels+=["runtime","pch"]
                for i,unit in enumerate(["runtime","pch"]):d[unit+"_cc1_ms"].append(intervals([cc[i]],["cc1"]))
        elif cc and tok[0]=="pitwall":
            assert len(cc)==2 and len(drivers)==1 and cc[0]["end_ns"]<cc[1]["start_ns"]
            labels=["program","host"]
            for i,unit in enumerate(labels):d[unit+"_cc1_ms"].append(intervals([cc[i]],["cc1"]))
        assert len(labels)==len(cc)
        units.add(tuple(labels))
        d["gcc_wall_ms"].append(driver)
        d["outside_gcc_ms"].append(total-driver)
        d["cc_as_union_ms"].append(native)
        d["link_ms"].append(link)
        d["trace_total_ms"].append(total)
    assert len(units)==1
    meta["trace"][tok[0]+"/"+tok[2]]=dict({k:med(v) for k,v in d.items() if max(v)>0},units=list(next(iter(units))))
for (stage,),rows in group(read("load",32),"stage").items():
    checks=[r["before"]["system_busy_pct"] for r in rows if r["before"]]
    assert max(checks)<5
    meta["quality"][stage]={"max_before_pct":max(checks),"during_pct":med([r["during"]["system_busy_pct"] for r in rows]),"max_steal_pct":max(r["during"]["steal_pct"] for r in rows)}
print(json.dumps(meta,indent=2,sort_keys=True))
