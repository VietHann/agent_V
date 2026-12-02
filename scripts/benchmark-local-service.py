import argparse
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser(description="Measure Agent V local test service in an isolated HOME (Linux).")
parser.add_argument("--binary", default="target/debug/agent-v")
parser.add_argument("--idle-seconds", type=int, choices=(6, 15, 30, 60), default=6)
args = parser.parse_args()
binary = str(Path(args.binary).resolve())
def own_stats(pid):
    raw = Path(f"/proc/{pid}/stat").read_text()
    fields = raw.rsplit(")", 1)[1].split()
    cpu = (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
    status = Path(f"/proc/{pid}/status").read_text().splitlines()
    rss = next(int(line.split()[1]) for line in status if line.startswith("VmRSS:"))
    peak = next(int(line.split()[1]) for line in status if line.startswith("VmHWM:"))
    return cpu, rss, peak
with tempfile.TemporaryDirectory() as home:
    env = dict(os.environ, HOME=home, AGENT_V_MODE="local")
    env.pop("TELEGRAM_BOT_TOKEN", None)
    env.pop("TELEGRAM_OWNER_ID", None)
    root = Path(home) / ".local/state/agent-v"
    def run(*command):
        p = subprocess.run([binary, *command], env=env, capture_output=True, text=True, timeout=15, check=True)
        return p.stdout
    run("--data-check")
    proc = subprocess.Popen([binary, "--local-service"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        time.sleep(1)
        assert proc.poll() is None, "Service exited"
        start = time.monotonic()
        first = own_stats(proc.pid)
        time.sleep(args.idle_seconds)
        assert proc.poll() is None
        last = own_stats(proc.pid)
        elapsed = time.monotonic()-start
        started = time.monotonic()
        # Fixed bounded read-only workload; no external requests.
        for _ in range(8):
            run("--task-add", "RAM", "0", "5", "2")
        deadline = time.monotonic()+45
        while time.monotonic()<deadline:
            assert proc.poll() is None
            with sqlite3.connect(root/"agent-v.sqlite3", timeout=3) as db:
                done = db.execute("SELECT count(*) FROM jobs WHERE state='DONE'").fetchone()[0]
            if done==8:
                break
            time.sleep(0.25)
        else:
            raise AssertionError("Bounded queue workload did not complete")
        total = time.monotonic()-started
        final = own_stats(proc.pid)
        inventory = json.loads(run("--data-inventory"))
        result = {"profile":"local isolated debug or supplied binary","idle_seconds":round(elapsed,3),"idle_cpu_percent_one_core":round(100*(last[0]-first[0])/elapsed,3),"idle_rss_kib":last[1],"peak_rss_kib":final[2],"jobs_completed":8,"batch_elapsed_seconds":round(total,3),"database_bytes":inventory["database_bytes"],"wal_bytes":inventory["wal_bytes"]}
        print(json.dumps(result, ensure_ascii=False, indent=2))
        run("--data-check")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
    assert proc.returncode == 0, "Service did not exit cleanly"
