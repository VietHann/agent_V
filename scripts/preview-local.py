#!/usr/bin/python3
"""Run a local, disposable development preview; never install or start systemd."""
import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / "target/debug/agent-v"
PYTHON = "/usr/bin/python3"
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--check-only", action="store_true", help="Check local prerequisites; do not start a service")
parser.add_argument("--smoke-test", action="store_true", help="Open and close the test GUI automatically")
args = parser.parse_args()
if platform.system() != "Linux" or os.geteuid() == 0:
    raise SystemExit("Chạy bằng tài khoản thường trên Linux, không dùng sudo.")
if not BINARY.is_file() or not os.access(BINARY, os.X_OK):
    raise SystemExit("Chưa có binary: chạy cargo build --locked trong thư mục repo.")
gtk = subprocess.run([PYTHON, "-c", "import gi; gi.require_version('Gtk','3.0'); from gi.repository import Gtk; print(Gtk.get_major_version())"], capture_output=True, text=True, timeout=10)
if gtk.returncode != 0:
    raise SystemExit("Thiếu GTK3/PyGObject. Cài python3-gi và gir1.2-gtk-3.0.")
if not (os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY")) and not args.check_only:
    raise SystemExit("Không tìm thấy phiên desktop. Chạy từ Terminal trong Ubuntu Desktop.")
original_home = Path.home()
with tempfile.TemporaryDirectory(prefix="agent-v-preview-") as home:
    directory = Path(home)
    env = dict(os.environ, HOME=home, AGENT_V_MODE="local",
               XDG_CONFIG_HOME=str(directory/".config"), XDG_DATA_HOME=str(directory/".local/share"),
               XDG_STATE_HOME=str(directory/".local/state"), XDG_CACHE_HOME=str(directory/".cache"))
    for key in ("TELEGRAM_BOT_TOKEN", "TELEGRAM_OWNER_ID", "AGENT_V_GPT", "AGENT_V_GPT_MODEL"):
        env.pop(key, None)
    # X11 authentication may otherwise be looked up under the temporary HOME.
    if "XAUTHORITY" not in env and (original_home/".Xauthority").is_file():
        env["XAUTHORITY"] = str(original_home/".Xauthority")
    (directory/".agent-v-preview").touch(mode=0o600)
    config = directory/".config/agent-v"
    config.mkdir(mode=0o700, parents=True)
    cfg = config/"telegram.env"
    cfg.write_text("AGENT_V_MODE=local\nAGENT_V_GPT=0\n", encoding="utf-8")
    cfg.chmod(0o600)
    def run(*command):
        return subprocess.run([str(BINARY), *command], env=env, capture_output=True, text=True, timeout=15, check=True).stdout.strip()
    about = run("--about")
    run("--data-check")
    print(json.dumps({"binary_info":about,"gtk":gtk.stdout.strip(),"sqlite":"OK","isolated":True,"systemd_changed":False},ensure_ascii=False),flush=True)
    if not args.check_only:
        service = subprocess.Popen([str(BINARY), "--local-service"], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        gui = None
        try:
            time.sleep(0.5)
            if service.poll() is not None:
                raise RuntimeError("Service thử không khởi động được")
            cmd = [PYTHON, str(ROOT/"gui/gui.py"), "--local-preview"]
            if args.smoke_test:
                cmd.append("--smoke-test")
            gui = subprocess.Popen(cmd, env=env)
            while gui.poll() is None:
                if service.poll() is not None:
                    raise RuntimeError("Service thử đã thoát bất ngờ")
                time.sleep(0.25)
            if gui.returncode != 0:
                raise RuntimeError("GUI thử thoát với lỗi")
        finally:
            for child in (gui, service):
                if child is not None and child.poll() is None:
                    child.terminate()
                    try:
                        child.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        child.kill()
                        child.wait()
        print("Đã đóng bản test source; dữ liệu thử sẽ được dọn.", flush=True)
