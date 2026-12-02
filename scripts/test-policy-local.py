import json
import os
from pathlib import Path
import subprocess
import tempfile

binary = str(Path("target/debug/agent-v").resolve())
with tempfile.TemporaryDirectory() as home:
    env = dict(os.environ, HOME=home)
    def run(*args, success=True, data=None):
        p = subprocess.run([binary, *args], input=data, env=env, capture_output=True, text=True, timeout=30)
        assert (p.returncode == 0) == success, (args, p.returncode, p.stderr)
        return p.stdout
    run("--policy-set", "CPU", "off")
    run("--read-local", "check cpu", success=False)
    run("--read-local", "check laptop", success=False)
    run("--task-add", "CPU", "0", "5", "2", success=False)
    run("--schedule-add", "CPU", "60", "5", "2", success=False)
    run("--plugin-set", "/p_cpu", "CPU")
    aliases = json.loads(run("--plugin-json"))["aliases"]
    assert aliases[0]["tool_allowed"] is False
    run("--policy-set", "CPU", "on")
    run("--read-local", "check cpu")
    check = json.loads(run("--gpt-validate-context", data=json.dumps({"prompt":"hello","history":[]})))
    assert check == {"valid":True,"messages":1,"network_used":False}
    run("--gpt-validate-context", data='{"prompt":"hello","history":[],"role":"system"}', success=False)
    run("--ai-summary-preview", "history", success=False)
    run("--ai-summary-preview", "health")
    print("Policy and offline AI validation: OK")
