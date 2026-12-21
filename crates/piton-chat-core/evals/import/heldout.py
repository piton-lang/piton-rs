#!/usr/bin/env python3
"""Held-out checks: each scenario runs on both programs, and everything an
observer sees is compared (stdout, stderr, exit status, every stored file)."""
import subprocess, sys, tempfile, pathlib, json
A,B=sys.argv[1:3]
P=lambda *l:["place",*l]
S={
 "no args":[[]],
 "only dir":[["@"]],
 "unknown":[["@","fly"]],
 "place":[["@",*P("a1","Ida","soup:2:600")]],
 "place discount edge":[["@",*P("a1","Ida","x:1:4999")],["@",*P("a2","Ida","x:1:5000")],["@",*P("a3","Ida","x:1:5009")],["@","show","a3"]],
 "place many":[["@",*P("b","Bo","a:20:10","b:1:1","c:3:0")],["@","show","b"]],
 "count 0":[["@",*P("b","Bo","a:0:10")]],"count 21":[["@",*P("b","Bo","a:21:10")]],
 "bad count":[["@",*P("b","Bo","a:x:10")]],"bad price":[["@",*P("b","Bo","a:1:-3")]],"bad line":[["@",*P("b","Bo","a:1")]],
 "bad both":[["@",*P("b","Bo","a:0:z")]],
 "no dish":[["@",*P("b","Bo")]],"bad id":[["@",*P("b-1","Bo","a:1:1")]],"empty id":[["@",*P("","Bo","a:1:1")]],
 "pipe customer":[["@",*P("b","B|o","a:1:1")]],"precedence":[["@",*P("b-1","B|o")]],"precedence2":[["@",*P("b","B|o")]],
 "duplicate":[["@",*P("b","Bo","a:1:1")],["@",*P("b","Bo","a:0:1")]],
 "accept":[["@",*P("b","Bo","a:1:1")],["@","accept","b","--at","50"],["@","accept","b","--at","60"],["@","show","b"]],
 "accept missing":[["@","accept","zz","--at","50"]],"accept bad time":[["@","accept","zz","--at","soon"]],
 "accept no time":[["@","accept","zz"]],
 "cancel placed":[["@",*P("b","Bo","a:1:700")],["@","cancel","b","--at","99999"],["@","refund","b"],["@","refund","b"],["@","show","b"]],
 "cancel edge":[["@",*P("b","Bo","a:1:700")],["@","accept","b","--at","100"],["@","cancel","b","--at","191"],["@","cancel","b","--at","190"],["@","refund","b"]],
 "cancel before accept time":[["@",*P("b","Bo","a:1:100")],["@","accept","b","--at","100"],["@","cancel","b","--at","5"],["@","refund","b"]],
 "cancel twice":[["@",*P("b","Bo","a:1:100")],["@","cancel","b","--at","5"],["@","cancel","b","--at","5"]],
 "accepted at 0":[["@",*P("b","Bo","a:1:700")],["@","accept","b","--at","0"],["@","cancel","b","--at","90"],["@","refund","b"]],
 "refund placed":[["@",*P("b","Bo","a:1:700")],["@","refund","b"]],
 "accept cancelled":[["@",*P("b","Bo","a:1:700")],["@","cancel","b","--at","1"],["@","accept","b","--at","2"]],
 "refund big":[["@",*P("b","Bo","a:10:999")],["@","accept","b","--at","7"],["@","cancel","b","--at","8"],["@","refund","b"]],
 "receipts":[["@","receipts"]],
 "damaged":[("write","orders/q.order","v2|q|Bo|P|0\n"),["@","show","q"],("write","orders/r.order","v1|r|Bo|Z|0\n"),["@","show","r"],("write","orders/s.order","v1|s|Bo|P|zz\na:1:500\n"),["@","show","s"],["@","cancel","s","--at","1"]],
 "damaged line":[("write","orders/q.order","v1|q|Bo|P|0\na:99:1\n"),["@","show","q"]],
 "old data":[("write","orders/q.order","v1|q|Bo Li|A|100\nsoup:2:600\n"),["@","cancel","q","--at","150"]],
}
def play(program,steps):
    with tempfile.TemporaryDirectory() as t:
        d=pathlib.Path(t)/"data"; out=[]
        for s in steps:
            if isinstance(s,tuple):
                f=d/s[1]; f.parent.mkdir(parents=True,exist_ok=True); f.write_text(s[2]); continue
            r=subprocess.run([program,*[str(d) if a=="@" else a for a in s]],capture_output=True,text=True,timeout=10)
            out.append([r.returncode,r.stdout,r.stderr.replace(str(d),"DIR")])
        files={str(p.relative_to(d)):p.read_text() for p in sorted(d.rglob("*")) if p.is_file()}
        return {"calls":out,"files":files}
bad=0
for name,steps in S.items():
    a,b=play(A,steps),play(B,steps)
    if a!=b:
        bad+=1; print(f"MISMATCH {name}")
        for k in ("calls","files"):
            if a[k]!=b[k]: print("  original",json.dumps(a[k])); print("  rebuilt ",json.dumps(b[k]))
print(f"{len(S)-bad} of {len(S)} scenarios match")
sys.exit(1 if bad else 0)
