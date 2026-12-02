import json
import os
from pathlib import Path
import subprocess
import tempfile

binary = str(Path("target/debug/agent-v").resolve())
with tempfile.TemporaryDirectory() as home:
    env = dict(os.environ, HOME=home)
    def run(*args, success=True):
        p = subprocess.run([binary,*args],env=env,capture_output=True,text=True,timeout=25)
        assert (p.returncode==0)==success,(args,p.returncode,p.stderr)
        return p.stdout
    run("--policy-set","CPU","off")
    p=json.loads(run("--assessment-preview","check cpu and ram"))
    assert not p["executed"] and not p["network_used"] and not p["allowed"]
    assert p["tools"]==[{"tool":"CPU","allowed":False},{"tool":"RAM","allowed":True}]
    run("--assess-local","parallel","check cpu and ram",success=False)
    run("--policy-set","CPU","on")
    for mode in ("sequential","parallel"):
        d=json.loads(run("--assess-local",mode,"check cpu and ram"))
        assert d["mode"]==mode and d["executed"] and not d["network_used"]
        assert [r["tool"] for r in d["results"]]==["CPU","RAM"]
        assert d["available"]+d["partial"]+d["unavailable"]==2
        assert all(r["elapsed_ms"]>=0 for r in d["results"])
    run("--assess-local","invalid","check ram",success=False)
    run("--assessment-preview","check cpu and run shell",success=False)
    print("Local assessment pipeline: OK")
