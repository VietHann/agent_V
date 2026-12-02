import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time

binary = str(Path("target/debug/agent-v").resolve())
with tempfile.TemporaryDirectory() as home:
    env = dict(os.environ, HOME=home)
    root = Path(home) / ".local/state/agent-v"
    db_path = root / "agent-v.sqlite3"
    def run(*args, success=True):
        p = subprocess.run([binary, *args], env=env, capture_output=True, text=True, timeout=20)
        assert (p.returncode == 0) == success, (args, p.returncode, p.stderr)
        return p.stdout
    run("--data-check")
    run("--policy-set", "CPU", "off")
    run("--task-add", "RAM", "3600", "5", "2")
    run("--schedule-add", "RAM", "3600", "5", "2")
    now = int(time.time())
    with sqlite3.connect(db_path) as db:
        db.execute("INSERT INTO observations(at,plan,delivered) VALUES(?,?,1)", (now,"RAM"))
        db.execute("INSERT INTO conversation(at,request,reply,plan) VALUES(?,?,?,?)", (now,"fixture private text","fixture reply","RAM"))
    run("--data-backup")
    backups = json.loads(run("--backup-list"))
    assert len(backups) == 1
    name = backups[0]["name"]
    path = root / name
    assert path.stat().st_mode & 0o777 == 0o600
    run("--backup-check", name)
    run("--data-export")
    files = list(root.glob("export-*.json"))
    assert len(files) == 1
    exported = files[0].read_text()
    assert "fixture private text" not in exported
    data = json.loads(exported)
    assert not data["includes_conversation_text"]
    assert len(data["observations"]) == 1 and len(data["jobs"]) == 1 and len(data["schedules"]) == 1
    assert "resources" in data
    run("--memory-clear")
    run("--policy-set", "CPU", "on")
    before = json.loads(run("--data-inventory"))
    run("--data-restore-history", name)
    run("--data-restore-history", name)
    after = json.loads(run("--data-inventory"))
    assert all(after[key] >= 0 for key in ("database_bytes","wal_bytes","shm_bytes","reusable_page_bytes"))
    counts = {r["kind"]:r["count"] for r in after["records"]}
    assert counts["metadata"] == 1 and counts["conversations"] == 0
    assert counts["jobs"] == 1 and counts["schedules"] == 1
    assert next(r for r in json.loads(run("--policy-json")) if r["tool"]=="CPU")["allowed"]
    assert before["retention_days"] == after["retention_days"]
    # Corrupt backup must fail validation and must never be imported.
    corrupt = root / "backup-00000000-0000-4000-8000-000000000000.sqlite3"
    corrupt.write_bytes(b"not a database")
    corrupt.chmod(0o600)
    run("--backup-check", corrupt.name, success=False)
    run("--data-restore-history", corrupt.name, success=False)
    run("--data-restore-history", "../bad", success=False)
    run("--backup-delete", corrupt.name)
    with sqlite3.connect(db_path) as db:
        db.execute("INSERT INTO observations(at,plan,delivered) VALUES(?,?,1)", (now-3*86400,"CPU"))
    run("--data-prune", "1")
    with sqlite3.connect(db_path) as db:
        assert db.execute("SELECT count(*) FROM observations").fetchone()[0] == 1
        assert db.execute("SELECT count(*) FROM jobs").fetchone()[0] == 1
    run("--data-check")
    print("Data recovery, export privacy and retention: OK")
