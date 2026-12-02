import os
import tempfile
from pathlib import Path
from unittest.mock import patch
import gui
from gi.repository import Gtk

with tempfile.TemporaryDirectory() as home, patch.dict(os.environ, {"HOME": home}), patch.object(gui, "CONFIG", Path(home) / ".config/agent-v/telegram.env"):
    # No subprocess, network, or actual desktop service in this test.
    with patch.object(gui.Dashboard, "refresh_service"), patch.object(gui.Dashboard, "refresh_queue"), patch.object(gui.Dashboard, "refresh_integration_metadata"), patch.object(gui.Dashboard, "run"):
        window = gui.Dashboard()
        window.show_all()
        assert window.foreground_visible()
        window.token.set_text("123:abc")
        window.owner.set_text("42")
        window.mode.set_active_id("local")
        window.connect_telegram()
        assert window.mode.get_active_id() == "telegram"
        assert window.run.call_args.args[0] == [gui.SYSTEMCTL, "--user", "restart", "agent-v.service"]
        window.apply()
        assert window.run.call_args.args[0] == [gui.SYSTEMCTL, "--user", "restart", "agent-v.service"]
        window.metric_stack.set_visible_child_name("overview")
        window.window_minimized = True
        assert not window.foreground_visible()
        window.window_minimized = False
        window.metric_interval_select.set_active_id("15")
        assert window.metric_interval == 15
        window.chart_limit_select.set_active_id("30")
        assert window.chart_limit == 30
        window.chart_enabled.set_active(False)
        assert not window.chart.get_visible()
        window.live.set_active(False)
        window.queue_auto.set_active(False)
        saved = gui.load_ui_preferences()
        assert saved["metric_interval"] == 15
        assert saved["chart_limit"] == 30
        assert saved["show_chart"] is False
        assert saved["live_metrics"] is False
        assert saved["queue_auto"] is False
        window.show_metrics({"cpu": 10, "ram": 20}, None)
        assert "realtime vẫn khả dụng" in window.resource_alerts.get_text()
        window.shutdown_local()
        assert window.metric_timer is None
        window.shutdown_local()
        print("GUI interaction regression: OK")
