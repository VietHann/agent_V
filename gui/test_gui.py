import importlib.util
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("agent_v_gui", Path(__file__).with_name("gui.py"))
gui = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gui)

class LocalDiagnosticsTests(unittest.TestCase):
    def test_journal_redacts_unknown_messages_and_filters_errors(self):
        def event(message, priority):
            return json.dumps({"MESSAGE": message, "PRIORITY": str(priority), "__REALTIME_TIMESTAMP": "1800000000000000"})
        data = "\n".join([event("secret=should-not-appear", 3), event("Agent V đang chạy; chế độ giám sát chỉ đọc.", 6), event("Telegram chưa khả dụng; thử lại sau.", 6), "bad json"])
        result = gui.summarize_journal(data)
        self.assertNotIn("should-not-appear", result)
        self.assertIn("Service bắt đầu", result)
        self.assertIn("Telegram mất kết nối", result)
        errors = gui.summarize_journal(data, True)
        self.assertNotIn("Service bắt đầu", errors)
        self.assertIn("Telegram mất kết nối", errors)
    def test_export_is_private(self):
        with tempfile.TemporaryDirectory() as home, patch.dict(os.environ, {"HOME": home}):
            p = Path(gui.export_diagnostics("fixture"))
            self.assertEqual(p.stat().st_mode & 0o777, 0o600)
            self.assertEqual(p.parent.stat().st_mode & 0o777, 0o700)
            self.assertIn("fixture", p.read_text())
    def test_mode_legacy_and_roundtrip(self):
        with tempfile.TemporaryDirectory() as home, patch.object(gui, "CONFIG", Path(home) / "config" / "telegram.env"):
            values, _ = gui.load_config()
            self.assertEqual(values["AGENT_V_MODE"], "telegram")
            values["AGENT_V_MODE"] = "local"
            gui.save_config(values)
            self.assertEqual(gui.load_config()[0]["AGENT_V_MODE"], "local")
            values["AGENT_V_MODE"] = "unknown"
            with self.assertRaises(ValueError):
                gui.save_config(values)
    def test_chat_history_bounds(self):
        turns = [{"user": str(i), "assistant": "ok"} for i in range(7)]
        self.assertEqual([t["user"] for t in gui.bounded_chat_history(turns, "hi")], ["3","4","5","6"])
        large = [{"user": "x"*8192, "assistant": "y"*16384} for _ in range(4)]
        self.assertEqual(len(gui.bounded_chat_history(large, "hi")), 1)
    def test_handoff_is_plain_text_and_bounded(self):
        text = gui.handoff_text("Codex CLI", "Review a README", "Check grammar")
        self.assertIn("Review a README", text)
        self.assertIn("Check grammar", text)
        for app, task, criteria in [("unknown", "x", ""), ("Codex CLI", "", ""), ("Codex CLI", "x"*4097, ""), ("Codex CLI", "x", "y"*2049)]:
            with self.assertRaises(ValueError):
                gui.handoff_text(app, task, criteria)
        self.assertIn("Chưa xác minh", gui.handoff_review("manual report"))
        with self.assertRaises(ValueError):
            gui.handoff_review("x"*8193)
    def test_preference_choices(self):
        self.assertEqual(gui.preference_choice({"x": 15}, "x", (5,15,30), 5), 15)
        for value in (True, "15", 100, None):
            self.assertEqual(gui.preference_choice({"x": value}, "x", (5,15,30), 5), 5)
    def test_assessment_preview_formats_denial(self):
        text = gui.format_assessment({"executed":False,"allowed":False,"tools":[{"tool":"CPU","allowed":False}]})
        self.assertIn("Bị tắt", text)
        self.assertIn("chưa đọc chỉ số", text)
    def test_preview_rejects_installed_service_and_network_actions(self):
        for command in ("--telegram-check", "--telegram-test", "--gpt-login", "--gpt-chat-context", "--gpt-status", "--update", "--check-update", "--mcp-probe", "--mcp-visible", "--local-service", "--gui"):
            self.assertFalse(gui.preview_command_allowed([gui.AGENT, command]))
        self.assertFalse(gui.preview_command_allowed([gui.SYSTEMCTL, "--user", "stop", "agent-v.service"]))
        self.assertFalse(gui.preview_command_allowed(["/usr/bin/xdg-open", "https://example.org"]))
        self.assertTrue(gui.preview_command_allowed([gui.AGENT, "--queue-json"]))
        self.assertTrue(gui.preview_command_allowed([gui.AGENT, "--data-check"]))
    def test_ui_preferences_roundtrip(self):
        with tempfile.TemporaryDirectory() as home, patch.dict(os.environ, {"HOME": home}):
            self.assertEqual(gui.load_ui_preferences(), {})
            gui.save_ui_preferences({"theme": 2, "notifications": True})
            self.assertEqual(gui.load_ui_preferences(), {"theme": 2, "notifications": True})

if __name__ == "__main__":
    unittest.main()
