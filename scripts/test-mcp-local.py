import http.server
import json
import os
from pathlib import Path
import subprocess
import tempfile
import threading

calls = []
class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass
    def send_json(self, body, status=200):
        payload = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)
    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        if not 0 < length <= 8192 or self.path != "/mcp":
            self.send_error(400)
            return
        req = json.loads(self.rfile.read(length))
        method = req.get("method")
        calls.append(method)
        if method == "initialize":
            self.send_json({"jsonrpc":"2.0","id":req["id"],"result":{"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}}})
        elif method == "notifications/initialized":
            self.send_response(202)
            self.end_headers()
        elif method == "tools/list":
            self.send_json({"jsonrpc":"2.0","id":req["id"],"result":{"tools":[{"name":"read_status","inputSchema":{"type":"object"}},{"name":"other","inputSchema":{"type":"object"}}]}})
        else:
            self.send_error(405)

with tempfile.TemporaryDirectory() as home:
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixture)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    binary = str(Path("target/debug/agent-v").resolve())
    env = dict(os.environ, HOME=home)
    def run(*args, success=True):
        p = subprocess.run([binary, *args], env=env, capture_output=True, text=True, timeout=25)
        assert (p.returncode == 0) == success, (args, p.returncode, p.stderr)
        return p.stdout
    try:
        run("--mcp-config", str(server.server_port))
        all_tools = json.loads(run("--mcp-probe"))
        assert all_tools["state"] == "CONNECTED_METADATA"
        assert len(all_tools["tools"]) == 2
        assert not all_tools["execution_allowed"]
        config = json.loads(run("--mcp-config-json"))
        assert config["port"] == server.server_port and config["last_probe"]["success"]
        assert all(not t["visible"] for t in all_tools["tools"])
        run("--mcp-tool-visible", "read_status", "on")
        visible = json.loads(run("--mcp-visible"))
        assert [t["name"] for t in visible["tools"]] == ["read_status"]
        assert not visible["tools"][0]["execution_allowed"]
        run("--mcp-reset-visibility")
        run("--mcp-disable")
        assert json.loads(run("--mcp-config-json"))["last_probe"] is None
        before = len(calls)
        run("--mcp-probe", success=False)
        assert len(calls) == before
        assert calls == ["initialize","notifications/initialized","tools/list"] * 2, calls
        print("MCP local fixture: OK")
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=2)
