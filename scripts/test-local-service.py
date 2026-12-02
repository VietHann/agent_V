import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time

binary = str(Path("target/debug/agent-v").resolve())
with tempfile.TemporaryDirectory() as home:
    env = dict(os.environ, HOME=home)
    env.pop("TELEGRAM_BOT_TOKEN", None)
    env.pop("TELEGRAM_OWNER_ID", None)
    def run(*args, success=True):
        p = subprocess.run([binary, *args], env=env, capture_output=True, text=True, timeout=15)
        assert (p.returncode == 0) == success, (args, p.returncode, p.stderr)
        return p.stdout
    run("--task-add", "RAM", "0", "5", "2")
    env["AGENT_V_MODE"] = "local"
    proc = subprocess.Popen([binary], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        db_path = Path(home) / ".local/state/agent-v/agent-v.sqlite3"
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            assert proc.poll() is None, "Local service exited"
            with sqlite3.connect(db_path, timeout=2) as db:
                state = db.execute("SELECT state FROM jobs").fetchone()[0]
            if state == "DONE":
                break
            time.sleep(0.2)
        else:
            raise AssertionError("Local RAM job did not complete")
        # A second enqueue must be observed by the same running service connection.
        run("--task-add", "RAM", "0", "5", "2")
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            assert proc.poll() is None
            with sqlite3.connect(db_path, timeout=2) as db:
                done = db.execute("SELECT count(*) FROM jobs WHERE state='DONE'").fetchone()[0]
            if done == 2:
                break
            time.sleep(0.2)
        else:
            raise AssertionError("Reused connection did not observe new job")
        run("--local-service", success=False)
        run("--unknown-argument", success=False)
        print("Local service fixture: OK")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
    assert proc.returncode == 0
