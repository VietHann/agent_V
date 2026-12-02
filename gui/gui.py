#!/usr/bin/python3
"""Local GTK dashboard. Does not execute commands received from Telegram or GPT."""
import os
import json
import re
import stat
import subprocess
import tempfile
import threading
import time
from collections import deque
from pathlib import Path
import sys

import gi
gi.require_version("Gtk", "3.0")
from gi.repository import Gtk, GLib, Gio, Gdk

CONFIG = Path.home() / ".config/agent-v/telegram.env"
KEYS = ("TELEGRAM_BOT_TOKEN", "TELEGRAM_OWNER_ID", "AGENT_V_GPT", "AGENT_V_GPT_MODEL", "AGENT_V_MODE")
AGENT = "/usr/bin/agent-v"
SYSTEMCTL = "/usr/bin/systemctl"
LOCAL_PREVIEW = False


def preview_command_allowed(args):
    if len(args) < 2 or args[0] != AGENT:
        return False
    command = args[1]
    return not (command.startswith(("--gpt-", "--telegram-")) or command in ("--update", "--check-update", "--local-service", "--gui", "--mcp-probe", "--mcp-visible"))


def validate(values):
    if values["AGENT_V_MODE"] not in ("local", "telegram"):
        raise ValueError("Chế độ service không hợp lệ.")
    token = values["TELEGRAM_BOT_TOKEN"]
    owner = values["TELEGRAM_OWNER_ID"]
    model = values["AGENT_V_GPT_MODEL"]
    if token and not re.fullmatch(r"[0-9]+:[A-Za-z0-9_-]+", token):
        raise ValueError("Bot token không đúng định dạng.")
    if owner and (not re.fullmatch(r"[1-9][0-9]{0,18}", owner) or int(owner) > 2**63-1):
        raise ValueError("Telegram User ID phải là số dương hợp lệ.")
    if model and not re.fullmatch(r"[A-Za-z0-9._-]{1,128}", model):
        raise ValueError("Tên model không hợp lệ.")
    if values["AGENT_V_GPT"] not in ("0", "1"):
        raise ValueError("Cấu hình GPT không hợp lệ.")
    if values["AGENT_V_GPT"] == "1" and not model:
        raise ValueError("Hãy chọn model trước khi bật GPT.")


def load_config():
    values = dict.fromkeys(KEYS, "")
    values["AGENT_V_GPT"] = "0"
    values["AGENT_V_MODE"] = "telegram"
    lines = []
    if CONFIG.exists() or CONFIG.is_symlink():
        st = CONFIG.lstat()
        if not stat.S_ISREG(st.st_mode) or st.st_uid != os.getuid() or st.st_mode & 0o077:
            raise ValueError("File cấu hình phải thuộc tài khoản hiện tại và có quyền 0600.")
        if st.st_size > 65536:
            raise ValueError("File cấu hình quá lớn.")
        lines = CONFIG.read_text(encoding="utf-8").splitlines()
        seen = set()
        for line in lines:
            key, sep, value = line.partition("=")
            if sep and key.strip() in KEYS:
                if key != key.strip() or key in seen:
                    raise ValueError("File cấu hình có dòng trùng hoặc định dạng không hỗ trợ.")
                seen.add(key)
                values[key] = value
    validate(values)
    return values, lines


def save_config(values):
    validate(values)
    _, lines = load_config()
    CONFIG.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    st = CONFIG.parent.lstat()
    if not stat.S_ISDIR(st.st_mode) or st.st_uid != os.getuid() or st.st_mode & 0o077:
        raise ValueError("Thư mục ~/.config/agent-v phải thuộc bạn và có quyền 0700.")
    preserved = [line for line in lines if line.partition("=")[0] not in KEYS]
    text = "\n".join(preserved + [f"{key}={values[key]}" for key in KEYS]) + "\n"
    fd, name = tempfile.mkstemp(prefix=".telegram-", dir=CONFIG.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as stream:
            stream.write(text)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(name, CONFIG)
    finally:
        if os.path.exists(name):
            os.unlink(name)


def load_ui_preferences():
    path = Path.home() / ".config/agent-v/ui.json"
    try:
        if path.is_symlink() or not path.is_file():
            return {}
        info = path.stat()
        if info.st_uid != os.getuid() or info.st_mode & 0o077 or info.st_size > 32768:
            return {}
        value = json.loads(path.read_text(encoding="utf-8"))
        return value if isinstance(value, dict) else {}
    except (OSError, ValueError):
        return {}


def save_ui_preferences(value):
    directory = Path.home() / ".config/agent-v"
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    info = directory.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise OSError("Unsafe settings directory")
    fd, name = tempfile.mkstemp(prefix=".ui-", dir=directory)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as output:
            json.dump(value, output, ensure_ascii=False)
            output.flush()
            os.fsync(output.fileno())
        os.replace(name, directory / "ui.json")
    finally:
        if os.path.exists(name):
            os.unlink(name)


# Only summarize fixed service journal entries. Never display raw MESSAGE or credentials.
def summarize_journal(text, errors_only=False):
    categories = {
        "Agent V đang chạy; chế độ giám sát chỉ đọc.": "Service bắt đầu",
        "Telegram chưa khả dụng; thử lại sau.": "Telegram mất kết nối",
        "Telegram: lỗi mạng hoặc hết thời gian kết nối.": "Telegram lỗi mạng",
        "Telegram: token không hợp lệ (401).": "Telegram token sai (401)",
        "Telegram: bị từ chối (403); hãy mở bot và gửi /start.": "Telegram bị từ chối (403)",
        "Telegram: yêu cầu không hợp lệ (400); kiểm tra User ID và gửi /start.": "Telegram yêu cầu sai (400)",
        "Telegram: xung đột polling hoặc webhook (409).": "Telegram xung đột polling/webhook (409)",
        "Telegram: quá nhiều yêu cầu (429).": "Telegram giới hạn yêu cầu (429)",
        "Telegram: máy chủ tạm thời lỗi.": "Telegram lỗi máy chủ",
        "Telegram: phản hồi không hợp lệ.": "Telegram phản hồi lỗi",
        "Telegram: polling đang hoạt động.": "Telegram polling hoạt động",
        "Telegram: bỏ qua tin nhắn không đáp ứng xác thực (ID, chat riêng, hoặc thời gian).": "Telegram từ chối xác thực",
        "Telegram: đã nhận yêu cầu hợp lệ.": "Telegram đã nhận tin",
        "Telegram: đã gửi phản hồi.": "Telegram đã gửi tin",
        "Không gửi được phản hồi Telegram.": "Telegram gửi thất bại",
        "Không đọc được hàng đợi SQLite.": "Lỗi hàng đợi",
        "Không lưu được mẫu tài nguyên.": "Lỗi lưu chỉ số",
        "Không cập nhật được tác vụ SQLite.": "Lỗi cập nhật tác vụ",
        "Không lưu được hội thoại cục bộ.": "Lỗi lưu hội thoại",
    }
    rows = []
    for line in text.splitlines()[-100:]:
        try:
            event = json.loads(line)
            if not isinstance(event, dict):
                continue
            priority = int(event.get("PRIORITY", 6))
            stamp = int(event["__REALTIME_TIMESTAMP"]) / 1000000
            msg = event.get("MESSAGE")
            category = categories.get(msg, "Sự kiện service (nội dung đã ẩn)") if isinstance(msg, str) else "Sự kiện service (nội dung đã ẩn)"
            is_error = priority <= 3 or (category.startswith("Telegram") and category not in ("Telegram polling hoạt động", "Telegram đã nhận tin", "Telegram đã gửi tin")) or category in ("Telegram mất kết nối", "Telegram gửi thất bại", "Lỗi hàng đợi", "Lỗi lưu chỉ số", "Lỗi cập nhật tác vụ", "Lỗi lưu hội thoại")
            if errors_only and not is_error:
                continue
            rows.append(time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(stamp)) + " | " + ("ERROR" if is_error else "INFO") + " | " + category)
        except (ValueError, TypeError, KeyError, OverflowError, OSError):
            continue
    return "\n".join(rows) or "Không có sự kiện phù hợp."


def service_journal(errors_only=False):
    result = subprocess.run(["/usr/bin/journalctl", "--user", "--unit=agent-v.service", "--lines=100", "--output=json", "--output-fields=PRIORITY,MESSAGE,__REALTIME_TIMESTAMP", "--no-pager"], capture_output=True, text=True, errors="replace", timeout=8)
    if result.returncode != 0 or len(result.stdout) > 2 * 1024 * 1024:
        raise OSError("Journal unavailable")
    return summarize_journal(result.stdout, errors_only)


def export_diagnostics(text):
    directory = Path.home() / ".local/state/agent-v"
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    info = directory.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise OSError("Unsafe diagnostics directory")
    fd, name = tempfile.mkstemp(prefix="diagnostics-", suffix=".txt", dir=directory)
    with os.fdopen(fd, "w", encoding="utf-8") as output:
        output.write("Agent V — nhật ký chẩn đoán đã lọc\n")
        output.write(text[:32768])
        output.write("\n")
    return name


def bounded_chat_history(turns, prompt):
    budget = 32768 - len(prompt.encode("utf-8"))
    kept = []
    for turn in reversed(turns[-4:]):
        size = len(turn["user"].encode("utf-8")) + len(turn["assistant"].encode("utf-8"))
        if size > budget:
            break
        kept.append(turn)
        budget -= size
    return list(reversed(kept))


HANDOFF_APPS = ("AGY Lab", "Codex CLI", "Claude Code", "Gemini CLI", "VS Code")
HANDOFF_STATES = ("DRAFT", "HANDED_OFF", "REVIEW", "DONE", "CANCELLED")


def handoff_text(app, task, acceptance):
    if app not in HANDOFF_APPS:
        raise ValueError("Ứng dụng không hợp lệ.")
    task, acceptance = task.strip(), acceptance.strip()
    if not task or len(task.encode("utf-8")) > 4096 or len(acceptance.encode("utf-8")) > 2048:
        raise ValueError("Yêu cầu phải có nội dung, tối đa 4096 byte; tiêu chí tối đa 2048 byte.")
    return "Ứng dụng dự kiến: " + app + "\nYêu cầu:\n" + task + "\nTiêu chí nghiệm thu:\n" + (acceptance or "Người dùng kiểm tra kết quả.") 


def handoff_review(result):
    result = result.strip()
    if not result or len(result.encode("utf-8")) > 8192:
        raise ValueError("Kết quả phải có nội dung, tối đa 8192 byte.")
    return "Đã nhận nội dung do người dùng nhập (" + str(len(result.encode("utf-8"))) + " byte). Chưa xác minh kết quả hoặc tác vụ thực tế."


def preference_choice(prefs, key, choices, default):
    value = prefs.get(key, default)
    return value if type(value) is int and value in choices else default


def format_assessment(data):
    if not data.get("executed"):
        rows = [r["tool"] + " | " + ("Cho phép" if r["allowed"] else "Bị tắt") for r in data["tools"]]
        return "Kế hoạch cục bộ — chưa đọc chỉ số\n" + "\n".join(rows) + "\n" + ("Có thể chạy" if data["allowed"] else "Không được phép chạy")
    lines = ["Đánh giá cục bộ | " + data["mode"] + " | " + str(data["elapsed_ms"]) + " ms",
             "Đầy đủ: " + str(data["available"]) + " | Một phần: " + str(data["partial"]) + " | Không khả dụng: " + str(data["unavailable"]),
             "Số công cụ thử lại: " + str(data["retry_count"])]
    for row in data["results"]:
        lines.append(row["tool"] + " | " + row["quality"] + " | " + str(row["elapsed_ms"]) + " ms\n" + row["text"])
    if data["incomplete_tools"]:
        lines.append("Chưa đủ dữ liệu: " + ", ".join(data["incomplete_tools"]))
    return "\n\n".join(lines)


class Dashboard(Gtk.Window):
    def __init__(self):
        super().__init__(title="Agent V — Trung tâm quản lý")
        self.set_default_size(940, 650)
        self.connect("destroy", Gtk.main_quit)
        self.busy = False
        self.buttons = []
        self.model_names = set()
        self.config_ok = True
        self.closing = False
        self.tray_icon = None
        self.tray_menu = None
        self.hidden_to_tray = False
        self.window_minimized = False
        self.connect("window-state-event", self.on_window_state)
        self.journal_busy = False
        self.connect('delete-event', self.on_window_delete)
        self.event_busy = False
        self.event_seen = None
        self.local_log = deque(maxlen=100)
        self.monitor_timer = None
        self.ui_preferences = load_ui_preferences()
        self.integration_poll_busy = False
        self.integration_timer = None
        self.alert_seen = None
        self.alert_poll_busy = False
        self.alert_timer = None
        self.queue_timer = None
        self.service_timer = None
        self.service_poll_busy = False
        self.queue_poll_busy = False
        self.connect('destroy', self.shutdown_local)

        header = Gtk.HeaderBar()
        header.set_title("Agent V")
        header.set_subtitle("BẢN TEST SOURCE · dữ liệu tạm, không sửa service đã cài" if LOCAL_PREVIEW else "Quản lý cục bộ · Rust background service")
        header.set_show_close_button(True)
        self.set_titlebar(header)
        outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        outer.set_border_width(16)
        self.add(outer)
        stack = Gtk.Stack(transition_type=Gtk.StackTransitionType.CROSSFADE)
        sidebar = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        sidebar.set_size_request(180, -1)
        self.label(sidebar, "THAO TÁC CHÍNH")
        for key, title in (("overview", "Tổng quan"), ("telegram", "Kết nối Telegram"), ("ai", "Thiết lập AI"), ("assistant", "Trợ lý AI"), ("updates", "Cập nhật")):
            self.button(sidebar, title, lambda key=key: stack.set_visible_child_name(key))
        self.label(sidebar, "NÂNG CAO")
        advanced = Gtk.ComboBoxText()
        for key, title in (("welcome", "Hướng dẫn"), ("integrations", "Tích hợp"), ("handoff", "Bàn giao công việc"), ("mcp", "MCP"), ("desktop", "Desktop"), ("tasks", "Tác vụ"), ("data", "Dữ liệu & quyền"), ("conversation", "Hội thoại"), ("plugins", "Plugins"), ("preferences", "Giao diện & thông báo"), ("alerts", "Cảnh báo"), ("logs", "Nhật ký"), ("about", "Giới thiệu")):
            advanced.append(key, title)
        advanced.connect("changed", lambda widget: stack.set_visible_child_name(widget.get_active_id()) if widget.get_active_id() else None)
        sidebar.pack_start(advanced, False, False, 0)
        split = Gtk.Box(spacing=16)
        split.pack_start(sidebar, False, False, 0)
        split.pack_start(stack, True, True, 0)
        outer.pack_start(split, True, True, 0)
        self.notice = Gtk.Label(label="Sẵn sàng", xalign=0)
        self.notice.set_line_wrap(True)
        outer.pack_end(self.notice, False, False, 0)

        overview = self.page(stack, "overview", "Tổng quan")
        self.health = Gtk.Label(label="Chọn Làm mới để đọc hệ thống.", xalign=0)
        self.health.set_selectable(True)
        self.health.set_line_wrap(True)
        overview.pack_start(self.health, False, False, 0)
        self.button(overview, "Làm mới hệ thống", lambda: self.run([AGENT, "--status"], output=self.health))
        self.live_metrics = Gtk.Label(label="Chưa có mẫu realtime", xalign=0)
        self.live_metrics.set_line_wrap(True)
        overview.pack_start(self.live_metrics, False, False, 0)
        self.live = Gtk.CheckButton(label="Theo dõi realtime (chỉ khi ở Tổng quan)")
        self.live.set_active(self.ui_preferences.get("live_metrics", True) is True)
        self.live.connect("toggled", self.save_live_preference)
        overview.pack_start(self.live, False, False, 0)
        self.metric_busy = False
        self.metric_stack = stack
        self.metric_interval = preference_choice(self.ui_preferences, "metric_interval", (5, 15, 30), 5)
        self.metric_timer = GLib.timeout_add_seconds(self.metric_interval, self.refresh_metrics)
        self.cached_history = None
        self.cached_history_at = 0.0
        self.chart_limit = preference_choice(self.ui_preferences, "chart_limit", (15, 30, 60), 60)
        self.resource_alerts = Gtk.Label(label="Cảnh báo: chưa có dữ liệu service", xalign=0)
        self.resource_alerts.set_line_wrap(True)
        overview.pack_start(self.resource_alerts, False, False, 0)
        self.resource_history = Gtk.Label(label="Lịch sử CPU / RAM", xalign=0)
        self.resource_history.set_line_wrap(True)
        self.chart_points = []
        self.chart = Gtk.DrawingArea()
        self.chart.set_size_request(-1, 150)
        self.chart.connect("draw", self.draw_resources)
        self.chart.set_no_show_all(True)
        self.chart.set_visible(self.ui_preferences.get("show_chart", True) is True)
        overview.pack_start(self.chart, False, False, 0)
        self.button(overview, "Làm mới chỉ số ngay (cả lịch sử)", lambda: self.refresh_metrics(True))
        overview.pack_start(self.resource_history, False, False, 0)
        self.service = Gtk.Label(label="Chưa kiểm tra service", xalign=0)
        overview.pack_start(self.service, False, False, 0)
        self.button(overview, "Thiết lập hoặc sửa kết nối Telegram", lambda: stack.set_visible_child_name("telegram"))
        self.button(overview, "Kiểm tra trạng thái service", self.refresh_service)
        self.mode = Gtk.ComboBoxText()
        self.mode.append("telegram", "Telegram + giám sát cục bộ")
        self.mode.append("local", "Chỉ giám sát cục bộ")
        self.mode.set_active_id("telegram")
        overview.pack_start(self.mode, False, False, 0)
        self.label(overview, "Chọn chế độ và bấm Bắt đầu. Chế độ cục bộ không nhận tin Telegram.")
        if LOCAL_PREVIEW:
            self.label(overview, "Đang thử binary mới với dữ liệu tạm. Service thử do launcher quản lý; không đổi systemd, không GPT/Telegram, không kết nối MCP thật, không cập nhật.")
            self.mode.set_sensitive(False)
        self.button(overview, "Bắt đầu / áp dụng cấu hình", self.apply)
        self.button(overview, "Dừng Agent V", lambda: self.run([SYSTEMCTL, "--user", "stop", "agent-v.service"], done=self.refresh_service))
        service_options = Gtk.Expander(label="Tùy chọn tự khởi động")
        service_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        self.button(service_box, "Bật tự khởi động", self.start_service)
        self.button(service_box, "Dừng và tắt tự khởi động", lambda: self.run([SYSTEMCTL, "--user", "disable", "--now", "agent-v.service"], done=self.refresh_service))
        service_options.add(service_box)
        overview.pack_start(service_options, False, False, 0)

        welcome = self.page(stack, "welcome", "Thiết lập")
        self.label(welcome, "1. Có thể chọn chế độ chỉ giám sát cục bộ ở Tổng quan, hoặc nhập token và User ID cho Telegram.")
        self.button(welcome, "Mở cấu hình Telegram", lambda: stack.set_visible_child_name("telegram"))
        self.label(welcome, "2. GPT là tùy chọn. Dừng service trước khi đăng nhập và chọn model.")
        self.button(welcome, "Mở AI Models", lambda: stack.set_visible_child_name("ai"))
        self.label(welcome, "3. Quay lại Tổng quan, bật service, rồi kiểm tra /help trong Telegram.")
        self.button(welcome, "Mở Tổng quan", lambda: stack.set_visible_child_name("overview"))
        self.label(welcome, "4. Mở Tích hợp để xem ứng dụng đã nhận diện; phát hiện không có nghĩa đã kết nối API.")
        self.button(welcome, "Mở Tích hợp", lambda: stack.set_visible_child_name("integrations"))

        settings = self.page(stack, "telegram", "Telegram")
        self.label(settings, "1. Nhập Bot Token từ BotFather và User ID của chính bạn. Token chỉ lưu trên laptop.")
        self.label(settings, "Bot Token")
        self.token = Gtk.Entry()
        self.token.set_visibility(False)
        self.token.set_placeholder_text("Bot token")
        settings.pack_start(self.token, False, False, 0)
        self.label(settings, "Telegram User ID (số, không phải username)")
        self.owner = Gtk.Entry()
        self.owner.set_placeholder_text("Telegram User ID của bạn")
        settings.pack_start(self.owner, False, False, 0)
        self.label(settings, "2. Mở bot trong Telegram và gửi /start. Sau đó kết nối Agent V.")
        self.button(settings, "Kết nối và khởi động Agent V", self.connect_telegram)
        self.telegram_result = Gtk.Label(label="Chưa xác minh kết nối Telegram.", xalign=0)
        self.telegram_result.set_line_wrap(True)
        self.telegram_result.set_selectable(True)
        settings.pack_start(self.telegram_result, False, False, 0)
        self.button(settings, "Kiểm tra token và webhook", lambda: self.check_telegram(False))
        self.button(settings, "Gửi tin nhắn kiểm tra", lambda: self.check_telegram(True))
        self.label(settings, "3. Nhắn /help hoặc /cpu cho bot. Nếu không phản hồi, mở Nhật ký để xem lỗi polling.")
        self.button(settings, "Xem nhật ký chẩn đoán", lambda: stack.set_visible_child_name("logs"))

        ai = self.page(stack, "ai", "AI Models")
        self.label(ai, "Đăng nhập qua trình duyệt chính thức. Hãy dừng service trước khi quản lý phiên GPT.")
        self.gpt_enabled = Gtk.CheckButton(label="Bật GPT cho yêu cầu giám sát chưa nhận diện")
        ai.pack_start(self.gpt_enabled, False, False, 0)
        self.model = Gtk.ComboBoxText.new_with_entry()
        self.model_entry = self.model.get_child()
        self.model_entry.set_placeholder_text("Model slug")
        ai.pack_start(self.model, False, False, 0)
        self.button(ai, "Lưu model và cấu hình GPT", self.save)
        self.button(ai, "Trạng thái phiên GPT cục bộ", lambda: self.run([AGENT, "--gpt-status"], output=self.gpt_result))
        self.button(ai, "Đăng nhập ChatGPT", lambda: self.gpt_action("--gpt-login"))
        self.button(ai, "Lấy danh sách model", lambda: self.gpt_action("--gpt-models"))
        self.button(ai, "Kiểm tra GPT inference", lambda: self.gpt_action("--gpt-check"))
        self.button(ai, "Thu hồi kết nối GPT", self.logout)
        self.gpt_result = Gtk.Label(label="Chưa kiểm tra kết nối.", xalign=0)
        self.gpt_result.set_line_wrap(True)
        ai.pack_start(self.gpt_result, False, False, 0)

        assistant = self.page(stack, "assistant", "Trợ lý AI")
        self.label(assistant, "Dùng model GPT đã chọn. Nội dung gửi tới GPT khi bạn xác nhận; không gửi toàn bộ lịch sử, không cấp quyền thực thi lệnh. Dừng service trước để tránh tranh chấp phiên đăng nhập.")
        self.ai_turns = []
        self.ai_last_prompt = ""
        self.ai_session_model = None
        self.ai_prompt = Gtk.TextView()
        self.ai_prompt.set_wrap_mode(Gtk.WrapMode.WORD_CHAR)
        self.ai_prompt.set_size_request(-1, 100)
        prompt_scroll = Gtk.ScrolledWindow()
        prompt_scroll.set_size_request(-1, 120)
        prompt_scroll.add(self.ai_prompt)
        assistant.pack_start(prompt_scroll, False, False, 0)
        self.ai_count = Gtk.Label(label="0 / 8192 byte", xalign=0)
        assistant.pack_start(self.ai_count, False, False, 0)
        self.ai_prompt.get_buffer().connect("changed", self.update_ai_count)
        self.ai_context = Gtk.CheckButton(label="Gửi lại tối đa 4 lượt hỏi–đáp trong phiên này")
        self.ai_context.set_active(False)
        assistant.pack_start(self.ai_context, False, False, 0)
        self.label(assistant, "Ngữ cảnh chỉ nằm trong RAM của GUI; không lưu tự động. Mỗi lần gửi đều cần xác nhận.")
        self.ai_output = Gtk.Label(label="Chưa có phản hồi", xalign=0)
        self.ai_output.set_line_wrap(True)
        self.ai_output.set_selectable(True)
        result_scroll = Gtk.ScrolledWindow()
        result_scroll.set_size_request(-1, 200)
        result_scroll.add(self.ai_output)
        assistant.pack_start(result_scroll, False, False, 0)
        self.ai_aux_output = Gtk.Label(label="Chưa có kết quả phân tích.", xalign=0)
        self.ai_aux_output.set_line_wrap(True)
        self.ai_aux_output.set_selectable(True)
        assistant.pack_start(self.ai_aux_output, False, False, 0)
        self.button(assistant, "Hỏi GPT", lambda: self.ask_local_ai("--gpt-chat"))
        self.button(assistant, "Xem lại ngữ cảnh được phép gửi", self.preview_ai_context)
        self.button(assistant, "Nạp lại câu hỏi gần nhất", self.restore_ai_prompt)
        self.button(assistant, "Xem trước kế hoạch Native Function Calling", lambda: self.ask_local_ai("--gpt-tool-preview"))
        self.button(assistant, "Xem trước chỉ số cục bộ (không gửi GPT)", lambda: self.run([AGENT, "--ai-summary-preview", "health"], output=self.ai_aux_output))
        self.button(assistant, "Xem trước thống kê hội thoại (không gửi GPT)", lambda: self.run([AGENT, "--ai-summary-preview", "history"], output=self.ai_aux_output))
        self.label(assistant, "Bản xem trước chỉ để tham khảo; khi yêu cầu GPT tóm tắt, dữ liệu được đọc lại.")
        self.button(assistant, "GPT tóm tắt chỉ số được phép", lambda: self.ask_local_ai("--gpt-health-summary"))
        self.button(assistant, "GPT tóm tắt thống kê hội thoại", lambda: self.ask_local_ai("--gpt-history-summary"))
        self.button(assistant, "Bắt đầu phiên AI mới", self.clear_ai_session)

        integrations = self.page(stack, "integrations", "Tích hợp")
        self.label(integrations, "Tự phát hiện CLI trong PATH, thư mục người dùng và NVM. Desktop apps lấy từ danh mục GNOME.")
        self.detected_cli = Gtk.Label(label="Đang chờ kiểm tra ứng dụng…", xalign=0)
        self.detected_cli.set_selectable(True)
        self.detected_cli.set_line_wrap(True)
        integrations.pack_start(self.detected_cli, False, False, 0)
        self.integration_metadata = Gtk.Label(label="Chưa đọc metadata phiên bản.", xalign=0)
        self.integration_metadata.set_line_wrap(True)
        self.integration_metadata.set_selectable(True)
        integrations.pack_start(self.integration_metadata, False, False, 0)
        self.button(integrations, "Quét lại ứng dụng và CLI", self.scan_integrations)
        self.button(integrations, "Kiểm tra phiên bản / khả năng tích hợp", self.refresh_integration_metadata)
        self.integration_auto = Gtk.CheckButton(label="Tự cập nhật nhận diện khi mở trang Tích hợp")
        self.integration_auto.set_active(self.ui_preferences.get("integration_auto", True) is True)
        self.integration_auto.connect("toggled", self.save_integration_preference)
        integrations.pack_start(self.integration_auto, False, False, 0)
        self.app_monitor = Gio.AppInfoMonitor.get()
        self.app_monitor_handler = self.app_monitor.connect("changed", self.on_apps_changed)
        self.apps = Gtk.ComboBoxText()
        integrations.pack_start(self.apps, False, False, 0)
        self.local_apps = []
        self.app_detail = Gtk.Label(label="Chọn ứng dụng để xem thông tin.", xalign=0)
        self.app_detail.set_line_wrap(True)
        integrations.pack_start(self.app_detail, False, False, 0)
        self.apps.connect("changed", self.describe_app)
        self.button(integrations, "Mở ứng dụng đã chọn tại máy", self.open_app)
        self.workspace_label = Gtk.Label(label="Chưa chọn workspace. Danh sách chỉ lưu cục bộ.", xalign=0)
        self.workspace_label.set_line_wrap(True)
        integrations.pack_start(self.workspace_label, False, False, 0)
        self.button(integrations, "Chọn thư mục workspace", self.choose_workspace)
        self.button(integrations, "Mở thư mục workspace đã chọn", self.open_workspace)
        self.button(integrations, "Mở workspace bằng VS Code tại máy", self.open_vscode_workspace)
        self.workspace_recent = Gtk.ComboBoxText()
        integrations.pack_start(self.workspace_recent, False, False, 0)
        self.workspace_recent.connect("changed", self.select_recent_workspace)
        self.button(integrations, "Xóa lịch sử workspace", self.clear_recent_workspaces)
        self.button(integrations, "Mở workspace bằng ứng dụng desktop đã chọn", self.open_selected_workspace)
        self.refresh_recent_workspaces()
        self.label(integrations, "Trạng thái native chỉ khớp executable trực tiếp, không phát hiện đầy đủ CLI chạy qua Node hoặc script. MCP chỉ đọc metadata; chưa điều phối coding agent.")
        self.button(integrations, "Mở tài liệu tích hợp", lambda: self.run(["/usr/bin/xdg-open", "https://github.com/VietHann/agent_V/blob/main/docs/RESEARCH.md"]))

        handoff = self.page(stack, "handoff", "Bàn giao công việc")
        self.label(handoff, "Phiếu công việc thủ công, chỉ giữ trong RAM của GUI. Agent V không tự gửi prompt tới coding agent, không thực thi lệnh, không theo dõi tiến trình bên ngoài. Trạng thái do bạn tự cập nhật.")
        self.handoff_app = Gtk.ComboBoxText()
        for name in HANDOFF_APPS:
            self.handoff_app.append_text(name)
        self.handoff_app.set_active(0)
        handoff.pack_start(self.handoff_app, False, False, 0)
        self.handoff_task = Gtk.TextView()
        self.handoff_task.set_wrap_mode(Gtk.WrapMode.WORD_CHAR)
        self.handoff_task.set_size_request(-1, 110)
        self.label(handoff, "Yêu cầu công việc (tối đa 4096 byte)")
        handoff.pack_start(self.handoff_task, False, False, 0)
        self.handoff_acceptance = Gtk.TextView()
        self.handoff_acceptance.set_wrap_mode(Gtk.WrapMode.WORD_CHAR)
        self.handoff_acceptance.set_size_request(-1, 80)
        self.label(handoff, "Tiêu chí nghiệm thu (tối đa 2048 byte)")
        handoff.pack_start(self.handoff_acceptance, False, False, 0)
        self.handoff_preview = Gtk.Label(label="Chưa có phiếu.", xalign=0)
        self.handoff_preview.set_line_wrap(True)
        self.handoff_preview.set_selectable(True)
        handoff.pack_start(self.handoff_preview, False, False, 0)
        self.button(handoff, "Xem trước phiếu công việc", self.preview_handoff)
        self.button(handoff, "Sao chép phiếu vào clipboard", self.copy_handoff)
        self.handoff_state = Gtk.ComboBoxText()
        for state in HANDOFF_STATES:
            self.handoff_state.append_text(state)
        self.handoff_state.set_active(0)
        self.label(handoff, "Trạng thái tự khai báo")
        handoff.pack_start(self.handoff_state, False, False, 0)
        self.handoff_result = Gtk.TextView()
        self.handoff_result.set_wrap_mode(Gtk.WrapMode.WORD_CHAR)
        self.handoff_result.set_size_request(-1, 120)
        self.label(handoff, "Dán kết quả hoặc ghi chú đã kiểm tra (tối đa 8192 byte)")
        handoff.pack_start(self.handoff_result, False, False, 0)
        self.handoff_review_label = Gtk.Label(label="Chưa có kết quả.", xalign=0)
        self.handoff_review_label.set_line_wrap(True)
        handoff.pack_start(self.handoff_review_label, False, False, 0)
        self.button(handoff, "Kiểm tra định dạng kết quả nhập", self.review_handoff)
        self.button(handoff, "Sao chép kết quả để tự đối chiếu", self.copy_handoff_result)
        self.button(handoff, "Tạo phiếu mới", self.clear_handoff)

        mcp = self.page(stack, "mcp", "MCP")
        self.label(mcp, "Chỉ kết nối server HTTP cục bộ đang chạy ở 127.0.0.1:<port>/mcp. Hỗ trợ handshake 2025; không gửi credential, không thực thi tool. Mọi kết nối do bạn chủ động yêu cầu.")
        self.mcp_port = Gtk.SpinButton.new_with_range(1, 65535, 1)
        self.mcp_port.set_value(3000)
        mcp.pack_start(self.mcp_port, False, False, 0)
        self.mcp_result = Gtk.Label(label="Chưa kiểm tra MCP", xalign=0)
        self.mcp_result.set_selectable(True)
        self.mcp_result.set_line_wrap(True)
        mcp.pack_start(self.mcp_result, False, False, 0)
        self.button(mcp, "Lưu và bật cấu hình endpoint", lambda: self.run([AGENT, "--mcp-config", str(self.mcp_port.get_value_as_int())], output=self.mcp_result))
        self.button(mcp, "Tắt MCP", lambda: self.run([AGENT, "--mcp-disable"], output=self.mcp_result))
        self.button(mcp, "Nạp cấu hình và trạng thái lần kiểm tra", lambda: self.read_metadata("--mcp-config-json", self.show_mcp_config))
        self.button(mcp, "Xem cấu hình", lambda: self.run([AGENT, "--mcp-status"], output=self.mcp_result))
        self.mcp_select = Gtk.ComboBoxText()
        mcp.pack_start(self.mcp_select, False, False, 0)
        self.mcp_select.connect("changed", lambda widget: self.mcp_tool.set_text(widget.get_active_id() or ""))
        self.button(mcp, "Kiểm tra kết nối và danh sách tool", lambda: self.read_metadata("--mcp-probe", self.show_mcp_tools, 25))
        self.button(mcp, "Xóa toàn bộ quyền hiển thị", self.reset_mcp_visibility)
        self.mcp_tool = Gtk.Entry(placeholder_text="Tên tool đã phát hiện")
        mcp.pack_start(self.mcp_tool, False, False, 0)
        self.button(mcp, "Cho phép hiển thị metadata", lambda: self.run([AGENT, "--mcp-tool-visible", self.mcp_tool.get_text().strip(), "on"], output=self.mcp_result))
        self.button(mcp, "Ẩn metadata tool", lambda: self.run([AGENT, "--mcp-tool-visible", self.mcp_tool.get_text().strip(), "off"], output=self.mcp_result))
        self.button(mcp, "Danh sách metadata được cho phép", lambda: self.run([AGENT, "--mcp-visible"], output=self.mcp_result))
        self.label(mcp, "Quyền hiển thị không cấp quyền thực thi. Không gửi metadata server cho GPT.")

        desktop = self.page(stack, "desktop", "Desktop")
        self.desktop_info = Gtk.Label(label="Chưa kiểm tra phiên desktop.", xalign=0)
        desktop.pack_start(self.desktop_info, False, False, 0)
        self.button(desktop, "Kiểm tra phiên desktop", self.desktop_status)
        self.label(desktop, "Màn hình khóa và quyền Wayland được giữ nguyên. Không gửi ảnh màn hình hoặc điều khiển chuột/bàn phím từ Telegram.")
        self.portal_result = Gtk.Label(label="Chưa kiểm tra dịch vụ desktop.", xalign=0)
        self.portal_result.set_line_wrap(True)
        desktop.pack_start(self.portal_result, False, False, 0)
        self.button(desktop, "Kiểm tra dịch vụ portal và thông báo", self.check_desktop_services)
        self.button(desktop, "Thu nhỏ cửa sổ Agent V", self.iconify)
        self.button(desktop, "Phóng to cửa sổ Agent V", self.maximize)
        self.button(desktop, "Khôi phục kích thước cửa sổ", self.unmaximize)
        self.label(desktop, "Chỉ quản lý cửa sổ Agent V. Kiểm tra portal không cấp quyền chụp màn hình hay điều khiển ứng dụng khác.")

        tasks = self.page(stack, "tasks", "Tác vụ")
        self.task_result = Gtk.Label(label="Lịch sử tối đa 64 tác vụ giám sát; hiển thị 20 tác vụ mới nhất.", xalign=0)
        self.task_result.set_selectable(True)
        self.task_result.set_line_wrap(True)
        tasks.pack_start(self.task_result, False, False, 0)
        self.queue_filter = Gtk.ComboBoxText()
        for value in ("ALL", "QUEUED", "RUNNING", "PAUSED", "DONE", "FAILED", "CANCELLED"):
            self.queue_filter.append_text(value)
        self.queue_filter.set_active(0)
        tasks.pack_start(self.queue_filter, False, False, 0)
        self.queue_filter.connect("changed", lambda *_: self.refresh_queue())
        self.queue_select = Gtk.ComboBoxText()
        tasks.pack_start(self.queue_select, False, False, 0)
        self.queue_select.connect("changed", self.select_task_id)
        self.queue_live = Gtk.Label(label="Chưa tải hàng đợi", xalign=0)
        self.queue_live.set_line_wrap(True)
        self.queue_live.set_selectable(True)
        tasks.pack_start(self.queue_live, False, False, 0)
        self.button(tasks, "Làm mới bảng trạng thái tác vụ", self.refresh_queue)
        self.queue_auto = Gtk.CheckButton(label="Tự làm mới hàng đợi mỗi 5 giây khi mở trang Tác vụ")
        tasks.pack_start(self.queue_auto, False, False, 0)
        self.queue_auto.set_active(self.ui_preferences.get("queue_auto", True) is True)
        self.queue_auto.connect("toggled", self.save_queue_preference)
        self.queue_poll_busy = False
        self.button(tasks, "Làm mới lịch sử", lambda: self.run([AGENT, "--tasks"], output=self.task_result))
        self.plan_text = Gtk.Entry(placeholder_text="kiểm tra CPU và RAM")
        tasks.pack_start(self.plan_text, False, False, 0)
        self.assessment_mode = Gtk.ComboBoxText()
        self.assessment_mode.append("sequential", "Tuần tự")
        self.assessment_mode.append("parallel", "Song song (tối đa 2 công cụ)")
        self.assessment_mode.set_active_id("sequential")
        tasks.pack_start(self.assessment_mode, False, False, 0)
        self.assessment_result = Gtk.Label(label="Chưa có báo cáo đánh giá.", xalign=0)
        self.assessment_result.set_line_wrap(True)
        self.assessment_result.set_selectable(True)
        tasks.pack_start(self.assessment_result, False, False, 0)
        self.button(tasks, "Kiểm tra quyền từng bước trong kế hoạch", lambda: self.run_assessment(True))
        self.button(tasks, "Đánh giá và tổng hợp chỉ số", lambda: self.run_assessment(False))
        self.label(tasks, "Bộ điều phối chỉ đọc tối đa ba chỉ số cục bộ; không gọi AI hoặc chạy ứng dụng khác.")
        self.button(tasks, "Đọc chỉ số ngay tại máy (JSON)", lambda: self.run([AGENT, "--read-local", self.plan_text.get_text().strip()], output=self.task_result))
        self.button(tasks, "Xem trước kế hoạch giám sát", lambda: self.run([AGENT, "--plan-preview", self.plan_text.get_text().strip()], output=self.task_result))
        self.button(tasks, "Tạo chuỗi tác vụ giám sát", self.submit_plan)
        self.label(tasks, "Kế hoạch cục bộ chỉ chấp nhận yêu cầu giám sát rõ ràng, tối đa ba công cụ.")

        self.label(tasks, "Hàng đợi cục bộ: tool chỉ đọc, chạy khi service hoạt động. Delay tính bằng giây.")
        self.queue_plan = Gtk.ComboBoxText()
        for tool in ("STATUS", "CPU", "RAM", "SWAP", "BATTERY", "TEMP", "LOAD", "UPTIME"):
            self.queue_plan.append_text(tool)
        self.queue_plan.set_active(0)
        tasks.pack_start(self.queue_plan, False, False, 0)
        self.queue_delay = Gtk.SpinButton.new_with_range(0, 2592000, 1)
        tasks.pack_start(self.queue_delay, False, False, 0)
        self.queue_priority = Gtk.SpinButton.new_with_range(0, 9, 1)
        self.queue_priority.set_value(5)
        tasks.pack_start(self.queue_priority, False, False, 0)
        self.label(tasks, "Delay (giây) và ưu tiên (0–9) ở hai ô trên. Tối đa 2 lần thử.")
        self.button(tasks, "Thêm tác vụ giám sát", lambda: self.run([AGENT, "--task-add", self.queue_plan.get_active_text(), str(self.queue_delay.get_value_as_int()), str(self.queue_priority.get_value_as_int()), "2"], output=self.task_result))
        self.button(tasks, "Xem hàng đợi và kết quả", lambda: self.run([AGENT, "--queue"], output=self.task_result))
        self.task_id = Gtk.Entry(placeholder_text="ID đầy đủ của tác vụ")
        tasks.pack_start(self.task_id, False, False, 0)
        self.button(tasks, "Chi tiết tác vụ theo ID", lambda: self.run([AGENT, "--task-detail", self.task_id.get_text().strip()], output=self.task_result))
        self.button(tasks, "Chỉnh delay và ưu tiên tác vụ chờ", lambda: self.run([AGENT, "--task-edit", self.task_id.get_text().strip(), str(self.queue_delay.get_value_as_int()), str(self.queue_priority.get_value_as_int())], output=self.task_result))
        self.button(tasks, "Xem tiến độ theo ID", lambda: self.run([AGENT, "--task-progress", self.task_id.get_text().strip()], output=self.task_result))
        self.button(tasks, "Tạm dừng tác vụ đang chờ", lambda: self.run([AGENT, "--task-pause", self.task_id.get_text().strip()], output=self.task_result))
        self.button(tasks, "Tiếp tục tác vụ", lambda: self.run([AGENT, "--task-resume", self.task_id.get_text().strip()], output=self.task_result))
        self.button(tasks, "Tạo tác vụ sau khi ID trên hoàn thành", lambda: self.run([AGENT, "--task-after", self.queue_plan.get_active_text(), self.task_id.get_text().strip(), str(self.queue_priority.get_value_as_int())], output=self.task_result))
        self.label(tasks, "Tối đa hai tác vụ giám sát đồng thời. Tiến độ theo số công cụ đã xử lý.")
        self.button(tasks, "Hủy tác vụ", lambda: self.run([AGENT, "--task-cancel", self.task_id.get_text().strip()], output=self.task_result))
        self.button(tasks, "Thử lại tác vụ thất bại", lambda: self.run([AGENT, "--task-retry", self.task_id.get_text().strip()], output=self.task_result))

        self.label(tasks, "Lịch định kỳ: khoảng thời gian tối thiểu 60 giây. Dùng tool và ưu tiên đã chọn ở trên.")
        self.schedule_interval = Gtk.SpinButton.new_with_range(60, 2592000, 60)
        self.schedule_interval.set_value(3600)
        tasks.pack_start(self.schedule_interval, False, False, 0)
        self.button(tasks, "Tạo lịch định kỳ", lambda: self.run([AGENT, "--schedule-add", self.queue_plan.get_active_text(), str(self.schedule_interval.get_value_as_int()), str(self.queue_priority.get_value_as_int()), "2"], output=self.task_result))
        self.schedule_select = Gtk.ComboBoxText()
        tasks.pack_start(self.schedule_select, False, False, 0)
        self.schedule_select.connect("changed", self.select_task_id)
        self.button(tasks, "Chọn lịch theo danh sách", lambda: self.load_selector("--schedule-json", self.schedule_select, "schedule"))
        self.button(tasks, "Danh sách lịch định kỳ", lambda: self.run([AGENT, "--schedule-list"], output=self.task_result))
        self.button(tasks, "Chỉnh lịch theo tool, khoảng thời gian và ưu tiên đã chọn", lambda: self.run([AGENT, "--schedule-edit", self.task_id.get_text().strip(), self.queue_plan.get_active_text(), str(self.schedule_interval.get_value_as_int()), str(self.queue_priority.get_value_as_int()), "2"], output=self.task_result))
        self.button(tasks, "Tạm dừng lịch theo ID", lambda: self.run([AGENT, "--schedule-pause", self.task_id.get_text().strip()], output=self.task_result))
        self.button(tasks, "Tiếp tục lịch theo ID", lambda: self.run([AGENT, "--schedule-resume", self.task_id.get_text().strip()], output=self.task_result))
        self.button(tasks, "Dừng lịch theo ID ở trên", lambda: self.run([AGENT, "--schedule-remove", self.task_id.get_text().strip()], output=self.task_result))

        data = self.page(stack, "data", "Dữ liệu & quyền")
        self.data_result = Gtk.Label(label="SQLite cục bộ; mặc định chỉ lưu metadata. Hội thoại nguyên văn là tùy chọn riêng.", xalign=0)
        self.data_result.set_selectable(True)
        self.data_result.set_line_wrap(True)
        data.pack_start(self.data_result, False, False, 0)
        for title, args in [("Tóm tắt lịch sử", ["--history"]), ("Bật lưu lịch sử", ["--memory", "on"]), ("Tắt lưu lịch sử", ["--memory", "off"]), ("Xuất JSON cục bộ", ["--data-export"]), ("Sao lưu SQLite", ["--data-backup"]), ("Danh sách quyền tool", ["--policy"])]:
            self.button(data, title, lambda a=args: self.run([AGENT]+a, output=self.data_result))
        self.button(data, "Thống kê dữ liệu và dung lượng SQLite", lambda: self.run([AGENT, "--data-inventory"], output=self.data_result))
        self.button(data, "Danh sách backup cục bộ", lambda: self.run([AGENT, "--backup-list"], output=self.data_result))
        self.button(data, "Kiểm tra tính toàn vẹn SQLite", lambda: self.run([AGENT, "--data-check"], output=self.data_result))
        self.button(data, "Trạng thái bộ nhớ", lambda: self.run([AGENT, "--memory-status"], output=self.data_result))
        self.button(data, "Nhập lịch sử JSON cũ", lambda: self.run([AGENT, "--data-import-legacy"], output=self.data_result))
        self.button(data, "Xem lịch sử đã nhập", lambda: self.run([AGENT, "--legacy-history"], output=self.data_result))
        self.backup_select = Gtk.ComboBoxText()
        data.pack_start(self.backup_select, False, False, 0)
        self.backup_select.connect("changed", self.select_backup_name)
        self.button(data, "Chọn backup theo danh sách", lambda: self.load_selector("--backup-list", self.backup_select, "backup"))
        self.backup_name = Gtk.Entry(placeholder_text="backup-UUID.sqlite3")
        data.pack_start(self.backup_name, False, False, 0)
        self.button(data, "Xóa backup đã chọn", self.delete_backup)
        self.button(data, "Kiểm tra backup đã chọn", lambda: self.run([AGENT, "--backup-check", self.backup_name.get_text().strip()], output=self.data_result))
        self.button(data, "Khôi phục metadata lịch sử từ backup", self.restore_history)
        self.label(data, "Chỉ nhập lịch sử công cụ, không khôi phục lịch chạy, quyền, hội thoại hoặc tác vụ đang chạy.")
        self.button(data, "Xóa lịch sử metadata", self.clear_memory)
        self.retention = Gtk.SpinButton.new_with_range(1, 365, 1)
        self.retention.set_value(30)
        self.label(data, "Thời gian lưu (ngày); thay đổi sẽ dọn bản ghi hết hạn.")
        data.pack_start(self.retention, False, False, 0)
        self.button(data, "Áp dụng retention", lambda: self.run([AGENT, "--data-prune", str(self.retention.get_value_as_int())], output=self.data_result))
        self.policy_tool = Gtk.ComboBoxText()
        for tool in ("STATUS", "CPU", "RAM", "SWAP", "BATTERY", "TEMP", "LOAD", "UPTIME"):
            self.policy_tool.append_text(tool)
        self.policy_tool.set_active(0)
        data.pack_start(self.policy_tool, False, False, 0)
        self.button(data, "Cho phép tool đã chọn", lambda: self.run([AGENT, "--policy-set", self.policy_tool.get_active_text(), "on"], output=self.data_result))
        self.button(data, "Tắt tool đã chọn", lambda: self.run([AGENT, "--policy-set", self.policy_tool.get_active_text(), "off"], output=self.data_result))
        self.permission_list = Gtk.Label(label="Chưa đọc quyền công cụ.", xalign=0)
        self.permission_list.set_line_wrap(True)
        data.pack_start(self.permission_list, False, False, 0)
        self.button(data, "Làm mới trạng thái quyền", self.refresh_permissions)

        conversation = self.page(stack, "conversation", "Hội thoại")
        self.label(conversation, "Mặc định không lưu nguyên văn. Nếu bật, chỉ lưu yêu cầu giám sát được chấp nhận và phản hồi đã gửi tại laptop; tối đa 500 bản ghi, theo retention. Bản backup SQLite có thể chứa nội dung. Không tự gửi lịch sử lên GPT.")
        self.conversation_text = Gtk.Label(label="Chưa đọc hội thoại.", xalign=0)
        self.conversation_text.set_selectable(True)
        self.conversation_text.set_line_wrap(True)
        conversation.pack_start(self.conversation_text, False, False, 0)
        self.search_conversation = Gtk.Entry(placeholder_text="Tìm theo câu hỏi hoặc tên công cụ")
        conversation.pack_start(self.search_conversation, False, False, 0)
        self.button(conversation, "Tóm tắt thống kê hội thoại", lambda: self.run([AGENT, "--conversation-summary"], output=self.conversation_text))
        self.button(conversation, "Xem hội thoại gần nhất", lambda: self.read_conversation(False))
        self.button(conversation, "Tìm hội thoại", lambda: self.read_conversation(True))
        self.conversation_cursor = None
        self.conversation_query = ""
        self.button(conversation, "Xem trang cũ hơn", self.older_conversation)
        self.conversation_id = Gtk.Entry(placeholder_text="ID bản ghi muốn xóa")
        conversation.pack_start(self.conversation_id, False, False, 0)
        self.button(conversation, "Xóa một bản ghi", self.delete_conversation_record)
        self.button(conversation, "Bật lưu nguyên văn (cục bộ)", self.enable_transcript)
        self.button(conversation, "Tắt lưu nguyên văn", lambda: self.run([AGENT, "--transcript", "off"], output=self.conversation_text))
        self.button(conversation, "Xóa hội thoại", self.clear_conversation)
        self.button(conversation, "Phản hồi chi tiết", lambda: self.run([AGENT, "--response-style", "detailed"], output=self.conversation_text))
        self.button(conversation, "Phản hồi ngắn gọn", lambda: self.run([AGENT, "--response-style", "compact"], output=self.conversation_text))

        plugins = self.page(stack, "plugins", "Plugins")
        self.tool_result = Gtk.Label(label="Tool registry chỉ đọc", xalign=0)
        self.tool_result.set_selectable(True)
        self.tool_result.set_line_wrap(True)
        plugins.pack_start(self.tool_result, False, False, 0)
        self.button(plugins, "Trạng thái alias plugin", lambda: self.run([AGENT, "--aliases-status"], output=self.tool_result))
        self.button(plugins, "Bật alias plugin", lambda: self.run([AGENT, "--aliases", "on"], output=self.tool_result))
        self.button(plugins, "Tắt alias plugin", lambda: self.run([AGENT, "--aliases", "off"], output=self.tool_result))
        self.button(plugins, "Danh sách tools", lambda: self.run([AGENT, "--tools"], output=self.tool_result))
        self.button(plugins, "Kiểm tra phiên bản và tương thích manifest", lambda: self.run([AGENT, "--plugin-check"], output=self.tool_result))
        self.button(plugins, "Danh sách alias plugin", lambda: self.run([AGENT, "--plugins"], output=self.tool_result))
        self.label(plugins, "Plugin dạng khai báo: chỉ ánh xạ alias đến tool có sẵn, không nạp mã thực thi.")
        self.alias_entry = Gtk.Entry(placeholder_text="/p_pin")
        plugins.pack_start(self.alias_entry, False, False, 0)
        self.alias_tool = Gtk.ComboBoxText()
        for tool in ("STATUS", "CPU", "RAM", "SWAP", "BATTERY", "TEMP", "LOAD", "UPTIME"):
            self.alias_tool.append_text(tool)
        self.alias_tool.set_active(0)
        plugins.pack_start(self.alias_tool, False, False, 0)
        self.alias_select = Gtk.ComboBoxText()
        plugins.pack_start(self.alias_select, False, False, 0)
        self.alias_select.connect("changed", self.select_alias)
        self.button(plugins, "Nạp danh sách alias và quyền", lambda: self.read_metadata("--plugin-json", self.show_aliases))
        self.button(plugins, "Xem trước alias (không lưu)", lambda: self.run([AGENT, "--plugin-preview", self.alias_entry.get_text().strip(), self.alias_tool.get_active_text()], output=self.tool_result))
        self.button(plugins, "Thêm / sửa alias", lambda: self.run([AGENT, "--plugin-set", self.alias_entry.get_text().strip(), self.alias_tool.get_active_text()], output=self.tool_result))
        self.button(plugins, "Xóa alias", lambda: self.run([AGENT, "--plugin-remove", self.alias_entry.get_text().strip()], output=self.tool_result))

        preferences = self.page(stack, "preferences", "Giao diện & thông báo")
        self.theme = Gtk.ComboBoxText()
        for label in ("Theo hệ thống", "Sáng", "Tối"):
            self.theme.append_text(label)
        self.theme.set_active(0)
        self.system_dark = Gtk.Settings.get_default().get_property("gtk-application-prefer-dark-theme")
        saved_theme = self.ui_preferences.get("theme", 0)
        if type(saved_theme) is int and saved_theme in (0, 1, 2):
            self.theme.set_active(saved_theme)
            Gtk.Settings.get_default().set_property("gtk-application-prefer-dark-theme", self.system_dark if saved_theme == 0 else saved_theme == 2)
        self.theme.connect("changed", self.change_theme)
        preferences.pack_start(self.theme, False, False, 0)
        self.notify_enabled = Gtk.CheckButton(label="Thông báo tác vụ hoàn thành / thất bại khi GUI đang mở")
        self.notify_enabled.set_active(self.ui_preferences.get("notifications") is True)
        self.notify_enabled.connect("toggled", self.save_notification_preference)
        preferences.pack_start(self.notify_enabled, False, False, 0)
        self.tray_enabled = Gtk.CheckButton(label="Bật biểu tượng System Tray (nếu desktop hỗ trợ)")
        preferences.pack_start(self.tray_enabled, False, False, 0)
        self.tray_enabled.connect("toggled", self.toggle_tray)
        self.tray_close = Gtk.CheckButton(label="Đóng cửa sổ để thu về tray")
        preferences.pack_start(self.tray_close, False, False, 0)
        self.tray_close.set_sensitive(False)
        self.tray_status = Gtk.Label(label="Tray đang tắt. GNOME có thể không hỗ trợ GTK tray.", xalign=0)
        self.tray_status.set_line_wrap(True)
        preferences.pack_start(self.tray_status, False, False, 0)
        self.button(preferences, "Thử thông báo desktop", lambda: self.notify_local("Agent V", "Thông báo thử nghiệm tại máy."))
        self.label(preferences, "Thiết lập giao diện và thông báo được lưu cục bộ. Chỉ thông báo khi GUI đang mở. Không gửi thông báo qua Telegram.")
        self.label(preferences, "Chu kỳ lấy mẫu realtime (giây)")
        self.metric_interval_select = Gtk.ComboBoxText()
        for value in (5, 15, 30):
            self.metric_interval_select.append(str(value), str(value) + " giây")
        self.metric_interval_select.set_active_id(str(self.metric_interval))
        self.metric_interval_select.connect("changed", self.change_metric_interval)
        preferences.pack_start(self.metric_interval_select, False, False, 0)
        self.label(preferences, "Phạm vi biểu đồ tài nguyên (số mẫu phút)")
        self.chart_limit_select = Gtk.ComboBoxText()
        for value in (15, 30, 60):
            self.chart_limit_select.append(str(value), str(value) + " mẫu")
        self.chart_limit_select.set_active_id(str(self.chart_limit))
        self.chart_limit_select.connect("changed", self.change_chart_limit)
        preferences.pack_start(self.chart_limit_select, False, False, 0)
        self.chart_enabled = Gtk.CheckButton(label="Hiển thị biểu đồ CPU / RAM / GPU")
        self.chart_enabled.set_active(self.ui_preferences.get("show_chart", True) is True)
        self.chart_enabled.connect("toggled", self.change_chart_visibility)
        preferences.pack_start(self.chart_enabled, False, False, 0)
        self.label(preferences, "Dashboard tự ngừng lấy mẫu khi thu nhỏ cửa sổ. Lịch sử dùng cache tối đa 60 giây; thông báo đã bật vẫn hoạt động.")

        alerts = self.page(stack, "alerts", "Cảnh báo")
        self.label(alerts, "Tùy chỉnh ngưỡng từng chỉ số. TEMP 60–100°C; RAM/ổ đĩa 50–99%; pin 5–50%. Cảnh báo pin chỉ khi đang xả.")
        self.alert_kind = Gtk.ComboBoxText()
        for kind in ("TEMP", "RAM", "DISK", "BATTERY"):
            self.alert_kind.append_text(kind)
        self.alert_kind.set_active(0)
        alerts.pack_start(self.alert_kind, False, False, 0)
        self.alert_threshold = Gtk.SpinButton.new_with_range(5, 100, 1)
        self.alert_threshold.set_value(90)
        alerts.pack_start(self.alert_threshold, False, False, 0)
        self.alert_enabled = Gtk.CheckButton(label="Bật cảnh báo đã chọn")
        self.alert_enabled.set_active(True)
        alerts.pack_start(self.alert_enabled, False, False, 0)
        self.alert_result = Gtk.Label(label="Chưa đọc cấu hình.", xalign=0)
        self.alert_result.set_line_wrap(True)
        self.alert_result.set_selectable(True)
        alerts.pack_start(self.alert_result, False, False, 0)
        self.button(alerts, "Xem cấu hình", lambda: self.run([AGENT, "--alert-settings"], output=self.alert_result))
        self.button(alerts, "Lưu ngưỡng và trạng thái", lambda: self.run([AGENT, "--alert-set", self.alert_kind.get_active_text(), str(self.alert_threshold.get_value_as_int()), "on" if self.alert_enabled.get_active() else "off"], output=self.alert_result))
        self.button(alerts, "Xem lịch sử cảnh báo", self.show_alert_events)
        self.alert_notifications = Gtk.CheckButton(label="Thông báo cảnh báo mới khi GUI đang mở")
        self.alert_notifications.set_active(self.ui_preferences.get("alert_notifications") is True)
        self.alert_notifications.connect("toggled", self.save_alert_preference)
        alerts.pack_start(self.alert_notifications, False, False, 0)

        logs = self.page(stack, "logs", "Nhật ký")
        self.log_text = Gtk.Label(label="Chưa có thao tác trong phiên GUI.", xalign=0)
        self.log_text.set_selectable(True)
        self.log_text.set_line_wrap(True)
        logs.pack_start(self.log_text, False, False, 0)
        self.button(logs, "Làm mới nhật ký thao tác", self.show_log)
        self.button(logs, "Xóa nhật ký phiên GUI", self.clear_log)
        self.service_log = Gtk.Label(label="Nhật ký service đã lọc; không hiển thị nội dung thô.", xalign=0)
        self.service_log.set_line_wrap(True)
        self.service_log.set_selectable(True)
        logs.pack_start(self.service_log, False, False, 0)
        self.button(logs, "Xem 100 sự kiện service gần nhất", lambda: self.read_service_log(False, False))
        self.button(logs, "Chỉ xem sự kiện lỗi", lambda: self.read_service_log(True, False))
        self.button(logs, "Xuất chẩn đoán đã lọc tại máy", lambda: self.read_service_log(False, True))

        updates = self.page(stack, "updates", "Cập nhật")
        self.update_result = Gtk.Label(label="Kiểm tra bản cập nhật theo kênh đang cài (chính thức hoặc RC).", xalign=0)
        self.update_result.set_line_wrap(True)
        updates.pack_start(self.update_result, False, False, 0)
        self.button(updates, "Kiểm tra phiên bản", lambda: self.run([AGENT, "--version"], output=self.update_result))
        self.button(updates, "Kiểm tra cập nhật", lambda: self.run([AGENT, "--check-update"], output=self.update_result))
        self.label(updates, "Cài bản cập nhật trong Terminal; xác nhận tải và apt tại máy, không tự nâng quyền.")
        self.button(updates, "Mở trình cập nhật trong Terminal", self.open_update_terminal)
        self.button(updates, "Mở trang Releases", lambda: self.run(["/usr/bin/xdg-open", "https://github.com/VietHann/agent_V/releases"]))

        about = self.page(stack, "about", "Giới thiệu")
        self.about_result = Gtk.Label(label="Agent V — Trợ lý quản lý Ubuntu", xalign=0)
        self.about_result.set_selectable(True)
        self.about_result.set_line_wrap(True)
        about.pack_start(self.about_result, False, False, 0)
        self.button(about, "Thông tin phiên bản và commit", lambda: self.run([AGENT, "--about"], output=self.about_result))
        self.label(about, "Bản cập nhật chỉ được công bố khi có release đã duyệt. Build thử nghiệm không phải bản cập nhật.")
        self.button(about, "Nhật ký thay đổi", lambda: self.run(["/usr/bin/xdg-open", "https://github.com/VietHann/agent_V/blob/main/CHANGELOG.md"]))
        self.button(about, "Báo lỗi", lambda: self.run(["/usr/bin/xdg-open", "https://github.com/VietHann/agent_V/issues"]))
        stack.connect("notify::visible-child-name", self.on_page_changed)

        try:
            values, _ = load_config()
            self.mode.set_active_id(values["AGENT_V_MODE"])
            self.token.set_text(values["TELEGRAM_BOT_TOKEN"])
            self.owner.set_text(values["TELEGRAM_OWNER_ID"])
            self.gpt_enabled.set_active(values["AGENT_V_GPT"] == "1")
            self.model_entry.set_text(values["AGENT_V_GPT_MODEL"])
            if values["AGENT_V_MODE"] == "telegram" and (not values["TELEGRAM_BOT_TOKEN"] or not values["TELEGRAM_OWNER_ID"]):
                stack.set_visible_child_name("telegram")
        except (OSError, ValueError):
            self.config_ok = False
            self.notice.set_text("Không đọc được cấu hình an toàn. Kiểm tra quyền file và định dạng tại máy.")

    def toggle_tray(self, widget):
        if widget.get_active():
            self.tray_icon = Gtk.StatusIcon.new_from_icon_name("agent-v")
            self.tray_icon.set_tooltip_text("Agent V — Trung tâm quản lý")
            self.tray_icon.connect("activate", lambda *_: self.restore_from_tray())
            self.tray_icon.connect("popup-menu", self.show_tray_menu)
            self.tray_icon.connect("notify::embedded", self.tray_embedding_changed)
            self.tray_icon.set_visible(True)
            self.tray_embedding_changed(self.tray_icon, None)
        else:
            self.restore_from_tray()
            if self.tray_icon is not None:
                self.tray_icon.set_visible(False)
                self.tray_icon = None
            self.tray_close.set_active(False)
            self.tray_close.set_sensitive(False)
            self.tray_status.set_text("Tray đang tắt.")

    def tray_embedding_changed(self, icon, _param):
        if self.closing or icon is not self.tray_icon:
            return
        embedded = icon.is_embedded()
        self.tray_close.set_sensitive(embedded)
        self.tray_status.set_text("Tray đã kết nối desktop." if embedded else "Desktop chưa hỗ trợ tray này; đóng cửa sổ sẽ thoát GUI bình thường.")
        if not embedded:
            self.tray_close.set_active(False)
            if self.hidden_to_tray:
                self.restore_from_tray()

    def restore_from_tray(self):
        self.hidden_to_tray = False
        self.show()
        self.deiconify()
        self.present()

    def on_window_delete(self, *_):
        if self.tray_icon is not None and self.tray_icon.is_embedded() and self.tray_close.get_active():
            self.hidden_to_tray = True
            self.hide()
            return True
        return False

    def show_tray_menu(self, _icon, button, event_time):
        menu = Gtk.Menu()
        for title, callback in (("Mở Agent V", self.restore_from_tray), ("Xem Tổng quan", self.tray_overview), ("Thoát GUI", self.destroy)):
            item = Gtk.MenuItem(label=title)
            item.connect("activate", lambda _item, fn=callback: fn())
            menu.append(item)
        menu.show_all()
        self.tray_menu = menu
        menu.popup(None, None, None, None, button, event_time)

    def tray_overview(self):
        self.restore_from_tray()
        self.metric_stack.set_visible_child_name("overview")

    def check_desktop_services(self):
        if self.busy:
            return
        self.set_busy(True)
        def worker():
            try:
                bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
                lines = []
                for name, label in (("org.freedesktop.portal.Desktop", "Desktop Portal"), ("org.freedesktop.Notifications", "Thông báo desktop")):
                    result = bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner", GLib.Variant("(s)", (name,)), GLib.VariantType.new("(b)"), Gio.DBusCallFlags.NONE, 3000, None)
                    lines.append(label + ": " + ("đang có service" if result.unpack()[0] else "chưa có service hoạt động"))
                GLib.idle_add(self.finish, True, "\n".join(lines) + "\nKhông yêu cầu hay thay đổi quyền.", self.portal_result, None, None)
            except GLib.Error:
                GLib.idle_add(self.finish, False, "Không đọc được session D-Bus.", self.portal_result, None, None)
        threading.Thread(target=worker, daemon=True).start()

    def read_service_log(self, errors_only, export):
        if LOCAL_PREVIEW:
            self.notice.set_text("Không đọc nhật ký service đã cài trong bản test source.")
            return
        if self.journal_busy or self.closing:
            return
        self.journal_busy = True
        def worker():
            try:
                text = service_journal(errors_only)
                if export:
                    path = export_diagnostics(text)
                    text = "Đã xuất bản chẩn đoán đã lọc: " + path
            except (OSError, subprocess.SubprocessError):
                text = "Không đọc hoặc xuất được nhật ký service."
            GLib.idle_add(self.receive_service_log, text)
        threading.Thread(target=worker, daemon=True).start()

    def receive_service_log(self, text):
        self.journal_busy = False
        if not self.closing:
            self.service_log.set_text(text)
        return False

    def open_update_terminal(self):
        if LOCAL_PREVIEW:
            self.notice.set_text("Không cập nhật bản cài từ chế độ test source.")
            return
        terminal = "/usr/bin/gnome-terminal"
        if not os.path.isfile(terminal) or not os.access(terminal, os.X_OK):
            self.update_result.set_text("Không có GNOME Terminal. Chạy agent-v --update trong Terminal tại máy.")
            return
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Mở Terminal để kiểm tra và cài bản cập nhật chính thức? Bạn vẫn cần xác nhận trực tiếp trong Terminal.")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            try:
                subprocess.Popen([terminal, "--", AGENT, "--update"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
                self.update_result.set_text("Đã yêu cầu mở trình cập nhật trong Terminal. Chưa xác nhận cài thành công.")
            except OSError:
                self.update_result.set_text("Không mở được Terminal.")

    def on_window_state(self, _widget, event):
        self.window_minimized = bool(event.new_window_state & Gdk.WindowState.ICONIFIED)
        return False

    def foreground_visible(self):
        return not self.closing and not self.hidden_to_tray and not self.window_minimized

    def save_live_preference(self, widget):
        self.ui_preferences["live_metrics"] = widget.get_active()
        self.persist_ui()

    def save_queue_preference(self, widget):
        self.ui_preferences["queue_auto"] = widget.get_active()
        self.persist_ui()

    def change_metric_interval(self, widget):
        value = widget.get_active_id()
        if value not in ("5", "15", "30"):
            return
        self.metric_interval = int(value)
        self.ui_preferences["metric_interval"] = self.metric_interval
        if self.metric_timer is not None:
            GLib.source_remove(self.metric_timer)
        self.metric_timer = GLib.timeout_add_seconds(self.metric_interval, self.refresh_metrics)
        self.persist_ui()

    def change_chart_limit(self, widget):
        value = widget.get_active_id()
        if value in ("15", "30", "60"):
            self.chart_limit = int(value)
            self.ui_preferences["chart_limit"] = self.chart_limit
            if self.chart.get_visible():
                self.chart.queue_draw()
            self.persist_ui()

    def change_chart_visibility(self, widget):
        visible = widget.get_active()
        self.chart.set_visible(visible)
        self.ui_preferences["show_chart"] = visible
        self.persist_ui()

    def shutdown_local(self, *_):
        if self.closing:
            return
        self.closing = True
        if self.metric_timer is not None:
            GLib.source_remove(self.metric_timer)
            self.metric_timer = None
        if self.tray_icon is not None:
            self.tray_icon.set_visible(False)
            self.tray_icon = None
        if self.monitor_timer is not None:
            GLib.source_remove(self.monitor_timer)
        if self.queue_timer is not None:
            GLib.source_remove(self.queue_timer)
        if self.alert_timer is not None:
            GLib.source_remove(self.alert_timer)
        if self.service_timer is not None:
            GLib.source_remove(self.service_timer)
        if self.integration_timer is not None:
            GLib.source_remove(self.integration_timer)
        if getattr(self, "app_monitor", None) is not None:
            self.app_monitor.disconnect(self.app_monitor_handler)

    def change_theme(self, widget):
        value = widget.get_active()
        Gtk.Settings.get_default().set_property("gtk-application-prefer-dark-theme", self.system_dark if value == 0 else value == 2)
        self.ui_preferences["theme"] = value
        self.persist_ui()

    def save_notification_preference(self, widget):
        self.ui_preferences["notifications"] = widget.get_active()
        self.event_seen = None
        self.persist_ui()

    def draw_resources(self, widget, cr):
        w, h = widget.get_allocated_width(), widget.get_allocated_height()
        if w < 80 or h < 60:
            return False
        cr.set_source_rgba(0.5, 0.5, 0.5, 0.20)
        for fraction in (0, .25, .5, .75, 1):
            y = 12 + fraction * (h - 35)
            cr.move_to(8, y)
            cr.line_to(w-8, y)
        cr.stroke()
        for key, rgb in (("cpu", (.26,.54,.90)), ("ram", (.15,.70,.46)), ("gpu", (.82,.53,.16))):
            cr.set_source_rgb(*rgb)
            cr.set_line_width(2)
            last = False
            points = self.chart_points[-self.chart_limit:]
            for i, point in enumerate(points):
                v = point.get(key)
                if not isinstance(v, (int, float)):
                    last = False
                    continue
                x = 8 + (w-16) * i / max(1, len(points)-1)
                y = 12 + (h-35) * (1-max(0,min(100,v))/100)
                if last:
                    cr.line_to(x,y)
                else:
                    cr.move_to(x,y)
                last = True
            cr.stroke()
        cr.set_source_rgb(.26,.54,.90)
        cr.move_to(8,h-5)
        cr.show_text("CPU")
        cr.set_source_rgb(.15,.70,.46)
        cr.move_to(55,h-5)
        cr.show_text("RAM")
        cr.set_source_rgb(.82,.53,.16)
        cr.move_to(105,h-5)
        cr.show_text("GPU")
        return False

    def notify_local(self, title, message):
        # Local desktop D-Bus only. No task result, user input or secrets.
        try:
            bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
            args = GLib.Variant("(susssasa{sv}i)", ("Agent V", 0, "agent-v", title, message, [], {}, 5000))
            bus.call("org.freedesktop.Notifications", "/org/freedesktop/Notifications", "org.freedesktop.Notifications", "Notify", args, GLib.VariantType.new("(u)"), Gio.DBusCallFlags.NONE, 3000, None, self.notification_done, None)
        except GLib.Error:
            self.notice.set_text("Desktop không hỗ trợ thông báo.")
    
    def notification_done(self, bus, result, _data):
        try:
            bus.call_finish(result)
        except GLib.Error:
            if not self.closing:
                self.notice.set_text("Không gửi được thông báo desktop.")

    def describe_app(self, *_):
        index = self.apps.get_active()
        if index < 0 or index >= len(self.local_apps):
            self.app_detail.set_text("Chưa chọn ứng dụng.")
            return
        app = self.local_apps[index]
        support = "file" if app.supports_files() else ("URI" if app.supports_uris() else "không khai báo")
        self.app_detail.set_text(app.get_display_name() + " | Desktop ID: " + (app.get_id() or "không rõ") + "\n" + (app.get_description() or "Không có mô tả")[:250] + "\nWorkspace: " + support + " | Chưa xác minh API điều phối.")

    def run_assessment(self, preview):
        if self.busy or self.closing:
            return
        text = self.plan_text.get_text().strip()
        if not text or len(text.encode("utf-8")) > 2048:
            self.notice.set_text("Nhập yêu cầu giám sát hợp lệ.")
            return
        args = [AGENT, "--assessment-preview", text] if preview else [AGENT, "--assess-local", self.assessment_mode.get_active_id(), text]
        self.assessment_result.set_text("Đang kiểm tra kế hoạch..." if preview else "Đang đọc chỉ số...")
        self.set_busy(True)
        def worker():
            try:
                data = json.loads(subprocess.check_output(args, text=True, timeout=20, stderr=subprocess.DEVNULL))
                GLib.idle_add(self.receive_metadata, self.show_assessment, data)
            except (OSError, ValueError, subprocess.SubprocessError):
                GLib.idle_add(self.assessment_failed)
        threading.Thread(target=worker, daemon=True).start()

    def assessment_failed(self):
        if not self.closing:
            self.set_busy(False)
            self.assessment_result.set_text("Kế hoạch không hợp lệ, quyền bị tắt hoặc đọc chỉ số thất bại.")
        return False

    def show_assessment(self, data):
        self.assessment_result.set_text(format_assessment(data))

    def read_metadata(self, command, callback, timeout=8):
        if LOCAL_PREVIEW and not preview_command_allowed([AGENT, command]):
            self.notice.set_text("Kết nối ngoài không được sử dụng trong bản test source.")
            return
        if self.busy or self.closing:
            return
        self.set_busy(True)
        def worker():
            try:
                data = json.loads(subprocess.check_output([AGENT, command], text=True, timeout=timeout, stderr=subprocess.DEVNULL))
            except (OSError, ValueError, subprocess.SubprocessError):
                data = None
            GLib.idle_add(self.receive_metadata, callback, data)
        threading.Thread(target=worker, daemon=True).start()

    def receive_metadata(self, callback, data):
        if self.closing:
            return False
        self.set_busy(False)
        if data is None:
            self.notice.set_text("Không đọc được metadata.")
        else:
            callback(data)
        return False

    def show_mcp_config(self, data):
        if data.get("port") is not None:
            self.mcp_port.set_value(data["port"])
        last = data.get("last_probe")
        text = ("Bật" if data.get("enabled") else "Tắt") + " | chỉ metadata"
        if last:
            text += "\nLần kiểm tra: " + time.strftime("%d/%m %H:%M:%S", time.localtime(last["at"])) + " | " + ("thành công" if last["success"] else "thất bại") + " | " + str(last["elapsed_ms"]) + " ms"
        else:
            text += "\nChưa có kết quả kiểm tra."
        self.mcp_result.set_text(text)

    def show_mcp_tools(self, data):
        self.mcp_select.remove_all()
        rows = data.get("tools", [])
        for row in rows:
            self.mcp_select.append(row["name"], row["name"] + (" | hiển thị" if row["visible"] else " | ẩn"))
        self.mcp_result.set_text("MCP: " + data["state"] + " | " + data["protocol"] + " | " + str(len(rows)) + " tools. Không thực thi.")

    def reset_mcp_visibility(self):
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Đặt lại toàn bộ quyền hiển thị MCP?")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            self.mcp_select.remove_all()
            self.run([AGENT, "--mcp-reset-visibility"], output=self.mcp_result)

    def show_aliases(self, data):
        self.alias_select.remove_all()
        self.alias_rows = {row["alias"]: row for row in data["aliases"]}
        for alias, row in self.alias_rows.items():
            enabled = row["global_enabled"] and row["tool_allowed"]
            self.alias_select.append(alias, alias + " → " + row["tool"] + (" | ON" if enabled else " | OFF"))
        self.tool_result.set_text("Schema " + str(data["schema_version"]) + " | " + str(len(self.alias_rows)) + " alias")

    def select_alias(self, widget):
        alias = widget.get_active_id()
        row = getattr(self, "alias_rows", {}).get(alias)
        if row:
            self.alias_entry.set_text(alias)
            tools = ("STATUS", "CPU", "RAM", "SWAP", "BATTERY", "TEMP", "LOAD", "UPTIME")
            if row["tool"] in tools:
                self.alias_tool.set_active(tools.index(row["tool"]))

    def select_task_id(self, widget):
        value = widget.get_active_id()
        if value:
            self.task_id.set_text(value)

    def select_backup_name(self, widget):
        value = widget.get_active_id()
        if value:
            self.backup_name.set_text(value)

    def load_selector(self, command, widget, kind):
        if self.busy:
            return
        self.set_busy(True)
        def worker():
            try:
                rows = json.loads(subprocess.check_output([AGENT, command], text=True, timeout=5, stderr=subprocess.DEVNULL))
                GLib.idle_add(self.fill_selector, widget, kind, rows)
            except (OSError, ValueError, subprocess.SubprocessError):
                GLib.idle_add(self.fill_selector, widget, kind, None)
        threading.Thread(target=worker, daemon=True).start()

    def fill_selector(self, widget, kind, rows):
        if self.closing:
            return False
        self.set_busy(False)
        if rows is None:
            self.notice.set_text("Không đọc được danh sách.")
            return False
        widget.remove_all()
        for row in rows:
            if kind == "backup":
                name = row["name"]
                widget.append(name, name + " | " + str(round(row["bytes"]/1024,1)) + " KiB")
            else:
                widget.append(row["id"], row["plan"] + " | " + ("PAUSED" if row["paused"] else "ACTIVE") + " | " + row["id"][:8])
        self.notice.set_text("Chọn một bản ghi trong danh sách." if rows else "Danh sách trống.")
        return False

    def refresh_queue(self):
        if self.closing or self.queue_poll_busy:
            return
        self.queue_poll_busy = True
        def worker():
            try:
                rows = json.loads(subprocess.check_output([AGENT, "--queue-json"], text=True, timeout=5, stderr=subprocess.DEVNULL))
            except (OSError, ValueError, subprocess.SubprocessError):
                rows = None
            GLib.idle_add(self.receive_queue, rows)
        threading.Thread(target=worker, daemon=True).start()

    def receive_queue(self, rows):
        self.queue_poll_busy = False
        if self.closing:
            return False
        if rows is None:
            self.queue_live.set_text("Không đọc được hàng đợi.")
            return False
        state = self.queue_filter.get_active_text()
        rows = [row for row in rows if state == "ALL" or row["state"] == state]
        selected = self.queue_select.get_active_id()
        self.queue_select.remove_all()
        for row in rows:
            self.queue_select.append(row["id"], row["id"][:8] + " | " + row["plan"] + " | " + row["state"])
        if selected and any(row["id"] == selected for row in rows):
            self.queue_select.set_active_id(selected)
        lines = [row["id"][:8] + " | " + row["plan"] + " | " + row["state"] + " | " + str(row["progress"]) + "% | P" + str(row["priority"]) for row in rows]
        self.queue_live.set_text("\n".join(lines[:30]) or "Không có tác vụ phù hợp.")
        return False

    def poll_queue(self):
        if self.closing:
            return False
        if self.foreground_visible() and self.queue_auto.get_active() and self.metric_stack.get_visible_child_name() == "tasks":
            self.refresh_queue()
        return True

    def save_alert_preference(self, widget):
        self.ui_preferences["alert_notifications"] = widget.get_active()
        self.alert_seen = None
        self.persist_ui()

    def show_alert_events(self):
        self.read_alert_events(True)

    def poll_alert_events(self):
        if self.closing:
            return False
        if self.alert_notifications.get_active():
            self.read_alert_events(False)
        else:
            self.alert_seen = None
        return True

    def read_alert_events(self, manual):
        if self.closing or self.alert_poll_busy:
            return
        self.alert_poll_busy = True
        def worker():
            try:
                rows = json.loads(subprocess.check_output([AGENT, "--alert-events"], text=True, timeout=5, stderr=subprocess.DEVNULL))
                GLib.idle_add(self.receive_alert_events, rows, manual)
            except (OSError, ValueError, subprocess.SubprocessError):
                GLib.idle_add(self.receive_alert_events, None, manual)
        threading.Thread(target=worker, daemon=True).start()

    def receive_alert_events(self, rows, manual):
        self.alert_poll_busy = False
        if self.closing:
            return False
        if rows is None:
            if manual:
                self.alert_result.set_text("Không đọc được lịch sử cảnh báo.")
            return False
        names = {"TEMP": "CPU nóng", "RAM": "RAM gần đầy", "DISK": "Ổ đĩa gần đầy", "BATTERY": "Pin yếu"}
        if manual:
            self.alert_result.set_text("\n".join(time.strftime("%d/%m %H:%M", time.localtime(row["at"])) + " | " + names.get(row["kind"], row["kind"]) + " | " + ("Bật" if row["active"] else "Hết cảnh báo") + " | " + str(round(row["value"], 1)) for row in rows[:30]) or "Chưa có cảnh báo.")
        latest = max((row["id"] for row in rows), default=0)
        if self.alert_notifications.get_active():
            if self.alert_seen is not None:
                new = [row for row in rows if row["id"] > self.alert_seen and row["active"] and time.time() - row["at"] < 180]
                if new:
                    self.notify_local("Agent V — Cảnh báo", ", ".join(sorted({names.get(row["kind"], row["kind"]) for row in new})))
            self.alert_seen = latest
        return False

    def poll_task_events(self):
        if self.closing:
            return False
        if self.event_busy:
            return True
        if not self.notify_enabled.get_active():
            self.event_seen = None
            return True
        self.event_busy = True
        def worker():
            try:
                events = json.loads(subprocess.check_output([AGENT, "--queue-events"], text=True, timeout=5, stderr=subprocess.DEVNULL))
                GLib.idle_add(self.receive_events, events)
            except (OSError, ValueError, subprocess.SubprocessError):
                GLib.idle_add(self.receive_events, None)
        threading.Thread(target=worker, daemon=True).start()
        return True

    def receive_events(self, events):
        self.event_busy = False
        if self.closing or not self.notify_enabled.get_active() or events is None:
            return False
        current = {(e["id"], e["state"], e["at"]) for e in events}
        if self.event_seen is not None:
            new = current-self.event_seen
            for state, label in (("DONE", "hoàn thành"), ("FAILED", "thất bại")):
                count = sum(1 for _, status, _ in new if status == state)
                if count:
                    self.notify_local("Agent V — Tác vụ", f"{count} tác vụ {label}. Xem trang Tác vụ.")
        self.event_seen = current
        return False

    def show_log(self):
        self.log_text.set_text("\n".join(self.local_log) or "Chưa có thao tác trong phiên GUI.")

    def clear_log(self):
        self.local_log.clear()
        self.show_log()

    def on_apps_changed(self, *_):
        if not self.closing:
            self.discover_apps()
            self.refresh_integration_metadata()

    def refresh_integration_metadata(self):
        if self.closing or self.integration_poll_busy:
            return
        self.integration_poll_busy = True
        def worker():
            try:
                rows = json.loads(subprocess.check_output([AGENT, "--integration-info"], text=True, timeout=5, stderr=subprocess.DEVNULL))
                lines = []
                for row in rows:
                    if row["detected"]:
                        source = {"npm_metadata": "npm", "deb_metadata": "Debian"}.get(row.get("version_source"), "chưa rõ")
                        candidates = row.get("candidates", [])
                        running = row.get("running_native", 0)
                        lines.append(row["label"] + " | " + (row["version"] or "chưa xác định version") + " (" + source + ") | " + str(len(candidates)) + " bản cài | native: " + str(running))
                        if len(candidates) > 1:
                            lines.append("  " + ", ".join(item["source"] + ": " + (item["version"] or "N/A") for item in candidates))
                    else:
                        lines.append(row["label"] + " | chưa phát hiện")
                GLib.idle_add(self.show_integration_metadata, "\n".join(lines))
            except (OSError, ValueError, subprocess.SubprocessError):
                GLib.idle_add(self.show_integration_metadata, "Không đọc được metadata ứng dụng.")
        threading.Thread(target=worker, daemon=True).start()

    def show_integration_metadata(self, text):
        self.integration_poll_busy = False
        if not self.closing:
            self.integration_metadata.set_text(text)
        return False

    def refresh_metrics(self, manual=False):
        if not self.foreground_visible() or self.metric_busy or (not manual and not self.live.get_active()) or self.metric_stack.get_visible_child_name() != "overview":
            return True
        self.metric_busy = True
        need_history = manual or self.cached_history is None or time.monotonic() - self.cached_history_at >= 60
        cached = self.cached_history
        def worker():
            sample, history = None, cached
            fresh = False
            try:
                sample = json.loads(subprocess.check_output([AGENT, "--metrics"], text=True, timeout=5, stderr=subprocess.DEVNULL))
            except (OSError, ValueError, subprocess.SubprocessError):
                pass
            if need_history:
                try:
                    history = json.loads(subprocess.check_output([AGENT, "--resource-history"], text=True, timeout=5, stderr=subprocess.DEVNULL))
                    fresh = True
                except (OSError, ValueError, subprocess.SubprocessError):
                    history = None
            GLib.idle_add(self.show_metrics, sample, history, fresh)
        threading.Thread(target=worker, daemon=True).start()
        return True

    def show_metrics(self, sample, history, fresh=False):
        self.metric_busy = False
        if self.closing:
            return False
        if fresh:
            self.cached_history = history
            self.cached_history_at = time.monotonic()
        elif history is None:
            self.cached_history = None
            self.cached_history_at = 0.0
        if sample is None:
            self.live_metrics.set_text("Không đọc được mẫu realtime.")
            if history is None:
                self.resource_alerts.set_text("Không đọc được lịch sử tài nguyên.")
            return False
        def fmt(key, unit="%"):
            value = sample.get(key)
            return "N/A" if value is None else f"{value:.1f}{unit}"
        self.live_metrics.set_text("CPU: " + fmt("cpu") + "   RAM: " + fmt("ram") +
            "\nỔ đĩa /: " + fmt("disk") + " | còn " + fmt("disk_free_gib", " GiB") +
            "\nGPU: " + str(sample.get("gpu_count", 0)) + " thiết bị | busy " + fmt("gpu") +
            "\nMạng: RX " + fmt("rx_bps", " B/s") + " | TX " + fmt("tx_bps", " B/s") +
            "\nSức khỏe pin: " + fmt("battery_health") + " | Nhiệt CPU: " + fmt("temp", " °C"))
        if history is None:
            self.resource_alerts.set_text("Không đọc được lịch sử tài nguyên; chỉ số realtime vẫn khả dụng.")
            self.resource_history.set_text("Lịch sử chưa khả dụng.")
            self.chart_points = []
            if self.chart.get_visible():
                self.chart.queue_draw()
            return False
        alerts = history.get("alerts", [])
        names = {"TEMP": "CPU nóng", "RAM": "RAM gần đầy", "DISK": "Ổ đĩa gần đầy", "BATTERY": "Pin yếu"}
        last_sample = history.get("last_sample")
        if last_sample is None or time.time() - last_sample > 150:
            self.resource_alerts.set_text("Cảnh báo: dữ liệu service chưa có hoặc đã cũ.")
        else:
            stale = history.get("stale_sensors", [])
            message = "Cảnh báo service: " + (", ".join(names.get(a["kind"], a["kind"]) for a in alerts) if alerts else "Không có cảnh báo đang ghi nhận")
            if stale:
                message += "\nCảm biến chưa có dữ liệu mới: " + ", ".join(stale)
            self.resource_alerts.set_text(message)
        points = history.get("history", [])
        self.chart_points = points
        if self.chart.get_visible():
            self.chart.queue_draw()
        def bars(key):
            return "".join("·" if p.get(key) is None else "▁▂▃▄▅▆▇█"[min(7, max(0, int(p[key]*8/100)))] for p in points[-30:])
        self.resource_history.set_text("Lịch sử (mẫu 60 giây):\nCPU " + bars("cpu") + "\nRAM " + bars("ram"))
        return False

    def enable_transcript(self):
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Bật lưu nội dung giám sát đã gửi và nhận tại máy? Tránh gửi thông tin bí mật. Backup SQLite có thể chứa nội dung.")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            self.run([AGENT, "--transcript", "on"], output=self.conversation_text)

    def clear_conversation(self):
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Xóa hội thoại đã lưu? Bản sao lưu cũ không bị xóa.")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            self.run([AGENT, "--conversation-clear"], output=self.conversation_text)

    def read_conversation(self, search):
        if self.busy:
            return
        self.conversation_query = self.search_conversation.get_text().strip() if search else ""
        self.conversation_cursor = None
        self.load_conversation_page()

    def older_conversation(self):
        if self.busy:
            return
        if self.conversation_cursor is None:
            self.conversation_text.set_text("Không còn trang cũ hơn hoặc chưa tải hội thoại.")
            return
        self.load_conversation_page()

    def load_conversation_page(self):
        self.set_busy(True)
        args = [AGENT, "--conversation-page", self.conversation_query, str(self.conversation_cursor if self.conversation_cursor is not None else 9223372036854775807)]
        def worker():
            try:
                rows = json.loads(subprocess.check_output(args, text=True, timeout=8, stderr=subprocess.DEVNULL))
                GLib.idle_add(self.show_conversation_page, rows)
            except (OSError, ValueError, subprocess.SubprocessError):
                GLib.idle_add(self.show_conversation_page, None)
        threading.Thread(target=worker, daemon=True).start()

    def show_conversation_page(self, rows):
        if self.closing:
            return False
        if rows is None:
            return self.finish(False, "Không đọc được hội thoại.", self.conversation_text, None, None)
        lines = []
        for row in rows:
            stamp = time.strftime("%Y-%m-%d %H:%M", time.localtime(row["at"]))
            lines.append("ID " + str(row["id"]) + " | " + stamp + " | " + row["plan"] + "\nBạn: " + row["request"] + "\nAgent V: " + row["reply"])
        self.conversation_cursor = rows[-1]["id"] if len(rows) == 20 else None
        self.set_busy(False)
        self.conversation_text.set_text("\n\n".join(lines) or "Chưa có hội thoại khớp.")
        return False

    def delete_conversation_record(self):
        record = self.conversation_id.get_text().strip()
        if not record.isascii() or not record.isdigit():
            self.notice.set_text("Nhập ID bản ghi hợp lệ.")
            return
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Xóa bản ghi hội thoại đã chọn? Backup cũ không thay đổi.")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            self.run([AGENT, "--conversation-delete", record], output=self.conversation_text)

    def delete_backup(self):
        name = self.backup_name.get_text().strip()
        if not name:
            self.notice.set_text("Chọn backup trước.")
            return
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Xóa bản backup đã chọn? Không thể hoàn tác thao tác này.")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            self.run([AGENT, "--backup-delete", name], output=self.data_result)

    def restore_history(self):
        name = self.backup_name.get_text().strip()
        if not re.fullmatch(r"backup-[0-9a-fA-F-]{36}\.sqlite3", name):
            self.notice.set_text("Nhập tên file backup đã tạo tại máy.")
            return
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Nhập metadata lịch sử từ backup cục bộ? Không ghi đè cấu hình hay chạy lại tác vụ.")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            self.run([AGENT, "--data-restore-history", name], output=self.data_result)

    def submit_plan(self):
        text = self.plan_text.get_text().strip()
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Tạo chuỗi tác vụ giám sát từ yêu cầu đã nhập?")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            self.run([AGENT, "--plan-add", text], output=self.task_result)

    def open_vscode_workspace(self):
        if LOCAL_PREVIEW:
            self.notice.set_text("Chế độ test source chỉ nhận diện ứng dụng; không mở ứng dụng khác với HOME tạm.")
            return
        folder = getattr(self, "workspace", None)
        if not folder or not os.path.isdir(folder):
            self.notice.set_text("Chọn workspace trước.")
            return
        app = Gio.DesktopAppInfo.new("code.desktop")
        if app is None:
            self.notice.set_text("Không tìm thấy ứng dụng VS Code đã đăng ký.")
            return
        try:
            ok = app.launch([Gio.File.new_for_path(folder)], None)
            self.notice.set_text("Đã yêu cầu VS Code mở workspace." if ok else "Không mở được workspace.")
        except GLib.Error:
            self.notice.set_text("Không mở được workspace bằng VS Code.")

    @staticmethod
    def textview_content(widget):
        buf = widget.get_buffer()
        return buf.get_text(buf.get_start_iter(), buf.get_end_iter(), False)

    def build_handoff(self):
        return handoff_text(self.handoff_app.get_active_text(), self.textview_content(self.handoff_task), self.textview_content(self.handoff_acceptance))

    def preview_handoff(self):
        try:
            self.handoff_preview.set_text(self.build_handoff())
        except ValueError as exc:
            self.handoff_preview.set_text(str(exc))

    def copy_handoff(self):
        try:
            text = self.build_handoff()
            dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Sao chép phiếu vào clipboard hệ thống? Ứng dụng khác có thể đọc clipboard. Không tự gửi hay chạy công việc.")
            response = dialog.run()
            dialog.destroy()
            if response == Gtk.ResponseType.YES:
                clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
                clipboard.set_text(text, -1)
                self.handoff_preview.set_text(text)
                self.notice.set_text("Đã sao chép phiếu. Bạn tự dán và kiểm tra ở ứng dụng đích.")
        except ValueError as exc:
            self.notice.set_text(str(exc))

    def review_handoff(self):
        try:
            self.handoff_review_label.set_text(handoff_review(self.textview_content(self.handoff_result)))
        except ValueError as exc:
            self.handoff_review_label.set_text(str(exc))

    def copy_handoff_result(self):
        text = self.textview_content(self.handoff_result).strip()
        try:
            handoff_review(text)
        except ValueError as exc:
            self.notice.set_text(str(exc))
            return
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Sao chép kết quả đã nhập vào clipboard hệ thống? Kiểm tra thông tin nhạy cảm trước.")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).set_text(text, -1)
            self.notice.set_text("Đã sao chép kết quả do bạn nhập.")

    def clear_handoff(self):
        self.handoff_task.get_buffer().set_text("")
        self.handoff_acceptance.get_buffer().set_text("")
        self.handoff_result.get_buffer().set_text("")
        self.handoff_preview.set_text("Chưa có phiếu.")
        self.handoff_review_label.set_text("Chưa có kết quả.")
        self.handoff_state.set_active(0)

    def persist_ui(self):
        try:
            save_ui_preferences(self.ui_preferences)
        except OSError:
            self.notice.set_text("Không lưu được tùy chọn cục bộ.")

    def refresh_recent_workspaces(self):
        self.workspace_recent.remove_all()
        recent = self.ui_preferences.get("workspaces", [])
        if not isinstance(recent, list):
            recent = []
        recent = [p for p in recent[:10] if isinstance(p, str) and os.path.isabs(p) and len(p) <= 4096]
        self.ui_preferences["workspaces"] = recent
        for path in recent:
            self.workspace_recent.append_text(path)

    def select_recent_workspace(self, widget):
        path = widget.get_active_text()
        if path and os.path.isdir(path):
            self.workspace = path
            self.workspace_label.set_text(path)
        elif path:
            self.workspace = None
            self.workspace_label.set_text("Workspace không còn tồn tại.")

    def remember_workspace(self, folder):
        recent = self.ui_preferences.get("workspaces", [])
        self.ui_preferences["workspaces"] = [folder] + [p for p in recent if p != folder][:9]
        self.persist_ui()
        self.refresh_recent_workspaces()
        self.workspace_recent.set_active(0)

    def clear_recent_workspaces(self):
        self.ui_preferences["workspaces"] = []
        self.workspace = None
        self.workspace_label.set_text("Đã xóa danh sách workspace cục bộ.")
        self.persist_ui()
        self.refresh_recent_workspaces()

    def open_selected_workspace(self):
        if LOCAL_PREVIEW:
            self.notice.set_text("Chế độ test source chỉ nhận diện ứng dụng; không mở ứng dụng khác với HOME tạm.")
            return
        folder = getattr(self, "workspace", None)
        index = self.apps.get_active()
        if not folder or not os.path.isdir(folder) or index < 0 or index >= len(self.local_apps):
            self.notice.set_text("Chọn workspace và ứng dụng desktop trước.")
            return
        app = self.local_apps[index]
        if not app.supports_files() and not app.supports_uris():
            self.notice.set_text("Ứng dụng không khai báo hỗ trợ mở file/thư mục.")
            return
        try:
            if app.supports_files():
                ok = app.launch([Gio.File.new_for_path(folder)], None)
            else:
                ok = app.launch_uris([Gio.File.new_for_path(folder).get_uri()], None)
            self.notice.set_text("Đã yêu cầu ứng dụng mở workspace." if ok else "Ứng dụng từ chối workspace.")
        except GLib.Error:
            self.notice.set_text("Không mở được workspace bằng ứng dụng này.")

    def choose_workspace(self):
        dialog = Gtk.FileChooserDialog(title="Chọn workspace", parent=self, action=Gtk.FileChooserAction.SELECT_FOLDER)
        dialog.add_buttons("Hủy", Gtk.ResponseType.CANCEL, "Chọn", Gtk.ResponseType.OK)
        if dialog.run() == Gtk.ResponseType.OK:
            folder = dialog.get_filename()
            if folder and os.path.isdir(folder):
                self.workspace = folder
                self.workspace_label.set_text(folder)
                self.remember_workspace(folder)
        dialog.destroy()

    def open_workspace(self):
        if LOCAL_PREVIEW:
            self.notice.set_text("Chế độ test source chỉ nhận diện ứng dụng; không mở ứng dụng khác với HOME tạm.")
            return
        folder = getattr(self, "workspace", None)
        if not folder or not os.path.isdir(folder):
            self.notice.set_text("Chọn workspace trước.")
            return
        try:
            Gio.AppInfo.launch_default_for_uri(Gio.File.new_for_path(folder).get_uri(), None)
        except GLib.Error:
            self.notice.set_text("Không mở được thư mục.")

    def clear_memory(self):
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text="Xóa lịch sử metadata và hội thoại? Bản sao lưu cũ không bị xóa.")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            self.run([AGENT, "--memory-clear"], output=self.data_result)

    def on_page_changed(self, stack, _param):
        page = stack.get_visible_child_name()
        if page == "about" and not self.busy:
            self.run([AGENT, "--about"], output=self.about_result)
        elif page == "tasks":
            self.refresh_queue()
        elif page == "overview":
            self.refresh_service()
        elif page == "integrations" and not self.busy:
            self.refresh_integration_metadata()

    def save_integration_preference(self, widget):
        self.ui_preferences["integration_auto"] = widget.get_active()
        self.persist_ui()

    def poll_integrations(self):
        if self.closing:
            return False
        if self.foreground_visible() and self.integration_auto.get_active() and self.metric_stack.get_visible_child_name() == "integrations" and not self.busy:
            self.refresh_integration_metadata()
        return True

    def scan_integrations(self):
        self.discover_apps()
        self.refresh_integration_metadata()
        self.run([AGENT, "--integrations"], output=self.detected_cli)

    def discover_apps(self):
        selected = self.local_apps[self.apps.get_active()].get_id() if 0 <= self.apps.get_active() < len(self.local_apps) else None
        self.apps.remove_all()
        self.local_apps = []
        names = ("agy lab", "agy-lab", "agylab", "antigravity", "visual studio code", "codex", "obsidian", "claude", "gemini")
        for app in Gio.AppInfo.get_all():
            name = app.get_name()
            if app.should_show() and any(key in name.casefold() for key in names):
                self.local_apps.append(app)
                self.apps.append_text(name)
        if self.local_apps:
            index = next((i for i, app in enumerate(self.local_apps) if selected and app.get_id() == selected), 0)
            self.apps.set_active(index)
        self.notice.set_text(f"Phát hiện {len(self.local_apps)} ứng dụng desktop tương thích.")

    def open_app(self):
        if LOCAL_PREVIEW:
            self.notice.set_text("Chế độ test source chỉ nhận diện ứng dụng; không mở ứng dụng khác với HOME tạm.")
            return
        index = self.apps.get_active()
        if index < 0 or index >= len(self.local_apps):
            self.notice.set_text("Hãy phát hiện và chọn ứng dụng trước.")
            return
        try:
            launched = self.local_apps[index].launch([], None)
            self.notice.set_text("Đã yêu cầu desktop mở ứng dụng." if launched else "Desktop không mở được ứng dụng.")
        except GLib.Error:
            self.notice.set_text("Desktop không mở được ứng dụng.")

    def desktop_status(self):
        session = os.environ.get("XDG_SESSION_TYPE", "không rõ")
        desktop = os.environ.get("XDG_CURRENT_DESKTOP", "không rõ")
        self.desktop_info.set_text(f"Session: {session}\nDesktop: {desktop}\nQuyền: thao tác tại máy")

    def page(self, stack, key, title):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        box.set_border_width(12)
        scroll = Gtk.ScrolledWindow()
        scroll.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        scroll.add(box)
        stack.add_titled(scroll, key, title)
        self.label(box, title)
        return box

    def label(self, box, text):
        label = Gtk.Label(label=text, xalign=0)
        label.set_line_wrap(True)
        box.pack_start(label, False, False, 0)

    def button(self, box, title, fn):
        button = Gtk.Button(label=title)
        button.connect("clicked", lambda _button: fn())
        box.pack_start(button, False, False, 0)
        self.buttons.append(button)

    def set_busy(self, busy):
        self.busy = busy
        for button in self.buttons:
            button.set_sensitive(not busy)

    def values(self):
        return {
            "TELEGRAM_BOT_TOKEN": self.token.get_text().strip(),
            "TELEGRAM_OWNER_ID": self.owner.get_text().strip(),
            "AGENT_V_GPT": "1" if self.gpt_enabled.get_active() else "0",
            "AGENT_V_GPT_MODEL": self.model_entry.get_text().strip(),
            "AGENT_V_MODE": self.mode.get_active_id(),
        }

    def save(self):
        if LOCAL_PREVIEW:
            self.notice.set_text("Bản test source không lưu cấu hình Telegram/GPT.")
            return False
        try:
            if not self.config_ok:
                raise ValueError("Hãy sửa cấu hình cục bộ rồi mở lại GUI.")
            save_config(self.values())
            self.notice.set_text("Đã lưu cấu hình cục bộ.")
            return True
        except (OSError, ValueError) as exc:
            self.notice.set_text(str(exc) if isinstance(exc, ValueError) else "Không lưu được cấu hình.")
            return False

    def valid_service_config(self):
        if self.mode.get_active_id() == "telegram" and (not self.token.get_text().strip() or not self.owner.get_text().strip()):
            self.notice.set_text("Hãy nhập token và User ID hoặc chọn chế độ cục bộ.")
            return False
        return True

    def start_service(self, autostart=True):
        if self.valid_service_config() and self.save():
            args = ["enable", "--now"] if autostart else ["start"]
            self.run([SYSTEMCTL, "--user"] + args + ["agent-v.service"], done=self.refresh_service)

    def apply(self):
        if self.valid_service_config() and self.save():
            self.run([SYSTEMCTL, "--user", "restart", "agent-v.service"], done=self.refresh_service)

    def connect_telegram(self):
        if LOCAL_PREVIEW:
            self.notice.set_text("Bản test source không kết nối Telegram.")
            return
        self.mode.set_active_id("telegram")
        if self.valid_service_config() and self.save():
            self.run([SYSTEMCTL, "--user", "restart", "agent-v.service"], done=self.telegram_started)

    def telegram_started(self):
        self.refresh_service()
        self.check_telegram(False)

    def check_telegram(self, send_test):
        if LOCAL_PREVIEW or self.busy:
            return
        values = self.values()
        try:
            validate(values)
            if not values["TELEGRAM_BOT_TOKEN"] or not values["TELEGRAM_OWNER_ID"]:
                raise ValueError("Nhập Bot Token và User ID trước.")
        except ValueError as exc:
            self.telegram_result.set_text(str(exc))
            return
        command = "--telegram-test" if send_test else "--telegram-check"
        env = os.environ.copy()
        env.update({key: values[key] for key in ("TELEGRAM_BOT_TOKEN", "TELEGRAM_OWNER_ID")})
        self.set_busy(True)
        self.telegram_result.set_text("Đang kiểm tra Telegram…")
        threading.Thread(target=self.execute, args=([AGENT, command], self.telegram_result, None, env, command), daemon=True).start()

    def refresh_service(self):
        if LOCAL_PREVIEW:
            self.service.set_text("Service thử: do launcher quản lý | systemd/autostart không thay đổi")
            return
        if self.closing or self.service_poll_busy:
            return
        self.service_poll_busy = True
        def worker():
            try:
                result = subprocess.run([SYSTEMCTL, "--user", "show", "--property=ActiveState,SubState,UnitFileState", "agent-v.service"], capture_output=True, text=True, timeout=5)
                fields = dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)
                states = {"active": "đang hoạt động", "inactive": "đã dừng", "failed": "lỗi", "activating": "đang khởi động", "deactivating": "đang dừng"}
                unit = {"enabled": "bật", "disabled": "tắt", "static": "static", "masked": "masked"}
                active = fields.get("ActiveState", "")
                state = fields.get("UnitFileState", "")
                message = ("Service: " + states.get(active, "không rõ") + " | Tự khởi động: " + unit.get(state, "không rõ")) if result.returncode == 0 else "Không đọc được trạng thái service."
            except (OSError, subprocess.SubprocessError):
                message = "Không đọc được trạng thái service."
            GLib.idle_add(self.receive_service_status, message)
        threading.Thread(target=worker, daemon=True).start()

    def receive_service_status(self, message):
        self.service_poll_busy = False
        if not self.closing:
            self.service.set_text(message)
        return False

    def poll_service(self):
        if self.closing:
            return False
        if self.foreground_visible() and self.metric_stack.get_visible_child_name() == "overview":
            self.refresh_service()
        return True

    def refresh_permissions(self):
        if self.busy:
            return
        self.set_busy(True)
        def worker():
            try:
                rows = json.loads(subprocess.check_output([AGENT, "--policy-json"], text=True, timeout=5, stderr=subprocess.DEVNULL))
                message = "\n".join(row["tool"] + (" — Cho phép" if row["allowed"] else " — Bị tắt") for row in rows)
                GLib.idle_add(self.finish, True, message, self.permission_list, None, None)
            except (OSError, ValueError, subprocess.SubprocessError):
                GLib.idle_add(self.finish, False, "Không đọc được quyền.", self.permission_list, None, None)
        threading.Thread(target=worker, daemon=True).start()

    def ai_prompt_text(self):
        buffer = self.ai_prompt.get_buffer()
        return buffer.get_text(buffer.get_start_iter(), buffer.get_end_iter(), False).strip()

    def update_ai_count(self, *_):
        self.ai_count.set_text(str(len(self.ai_prompt_text().encode("utf-8"))) + " / 8192 byte")

    def preview_ai_context(self):
        if not self.ai_context.get_active():
            self.ai_aux_output.set_text("Ngữ cảnh đang tắt. Chỉ gửi câu hỏi hiện tại.")
            return
        history = bounded_chat_history(self.ai_turns, self.ai_prompt_text())
        self.ai_aux_output.set_text("\n\n".join("Bạn: " + t["user"] + "\nGPT: " + t["assistant"] for t in history) or "Chưa có ngữ cảnh.")

    def restore_ai_prompt(self):
        self.ai_prompt.get_buffer().set_text(self.ai_last_prompt)

    def clear_ai_session(self):
        if self.busy:
            return
        self.ai_turns.clear()
        self.ai_session_model = None
        self.ai_last_prompt = ""
        self.ai_prompt.get_buffer().set_text("")
        self.ai_output.set_text("Phiên mới; ngữ cảnh cũ đã bỏ khỏi phiên GUI.")
        self.ai_aux_output.set_text("")
        self.ai_context.set_active(False)

    def receive_ai_reply(self, ok, message, prompt, command, model):
        if self.closing:
            return False
        self.set_busy(False)
        if command in ("--gpt-chat", "--gpt-chat-context"):
            if ok:
                if self.ai_session_model != model:
                    self.ai_turns.clear()
                self.ai_session_model = model
                self.ai_turns.append({"user": prompt, "assistant": message})
                self.ai_turns = self.ai_turns[-4:]
                self.ai_output.set_text("\n\n".join("Bạn: " + t["user"] + "\nGPT: " + t["assistant"] for t in self.ai_turns))
            else:
                self.ai_aux_output.set_text(message)
        else:
            self.ai_aux_output.set_text(message)
        self.notice.set_text("Hoàn thành." if ok else "GPT chưa trả kết quả hợp lệ.")
        return False

    def ask_local_ai(self, command):
        if LOCAL_PREVIEW:
            self.notice.set_text("GPT trực tuyến không nằm trong lượt test source này.")
            return
        if self.busy:
            return
        prompt = self.ai_prompt_text()
        model = self.model_entry.get_text().strip()
        if not model or (command in ("--gpt-chat", "--gpt-tool-preview") and not prompt):
            self.notice.set_text("Chọn model và nhập yêu cầu phù hợp.")
            return
        limit = 2048 if command == "--gpt-tool-preview" else 8192
        if command in ("--gpt-chat", "--gpt-tool-preview") and len(prompt.encode("utf-8")) > limit:
            self.notice.set_text("Nội dung vượt giới hạn " + str(limit) + " byte.")
            return
        payload = prompt
        detail = {"--gpt-chat": "Gửi câu hỏi đã nhập tới GPT?",
                  "--gpt-tool-preview": "Gửi yêu cầu tới GPT để xem trước kế hoạch? Không chạy công cụ.",
                  "--gpt-health-summary": "Gửi chỉ số giám sát được phép tới GPT?",
                  "--gpt-history-summary": "Gửi thống kê số lượt theo công cụ tới GPT? Không gửi nội dung hội thoại."}[command]
        if command == "--gpt-chat" and self.ai_context.get_active():
            if self.ai_turns and self.ai_session_model != model:
                self.notice.set_text("Model đã thay đổi. Bắt đầu phiên mới hoặc tắt ngữ cảnh trước khi gửi.")
                return
            history = bounded_chat_history(self.ai_turns, prompt)
            detail = "Gửi câu hỏi hiện tại cùng " + str(len(history)) + " lượt hỏi–đáp trước tới GPT?"
            payload = json.dumps({"prompt": prompt, "history": history}, ensure_ascii=False)
            command = "--gpt-chat-context"
        if command in ("--gpt-health-summary", "--gpt-history-summary"):
            payload = ""
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION, buttons=Gtk.ButtonsType.YES_NO, text=detail)
        response = dialog.run()
        dialog.destroy()
        if response != Gtk.ResponseType.YES:
            return
        if command in ("--gpt-chat", "--gpt-chat-context"):
            self.ai_last_prompt = prompt
        self.set_busy(True)
        def worker():
            try:
                status = subprocess.run([SYSTEMCTL, "--user", "show", "-p", "ActiveState", "--value", "agent-v.service"], capture_output=True, text=True, timeout=10)
                if status.returncode != 0 or status.stdout.strip() not in ("inactive", "failed"):
                    GLib.idle_add(self.block_gpt)
                    return
                env = os.environ.copy()
                env["AGENT_V_GPT_MODEL"] = model
                result = subprocess.run([AGENT, command], input=payload, capture_output=True, text=True, env=env, timeout=90)
                message = result.stdout.strip() if result.returncode == 0 else "GPT chưa trả kết quả hợp lệ. Kiểm tra model, phiên đăng nhập và hỗ trợ API."
                GLib.idle_add(self.receive_ai_reply, result.returncode == 0, message[:16384], prompt, command, model)
            except (OSError, subprocess.SubprocessError):
                GLib.idle_add(self.receive_ai_reply, False, "Không kết nối được GPT.", prompt, command, model)
        threading.Thread(target=worker, daemon=True).start()

    def gpt_action(self, command):
        if LOCAL_PREVIEW:
            self.notice.set_text("Không quản lý phiên GPT trong bản test source.")
            return
        if self.busy:
            return
        # Check at click time, not only at GUI startup.
        self.set_busy(True)
        self.notice.set_text("Đang kiểm tra service…")
        def worker():
            try:
                status = subprocess.run([SYSTEMCTL, "--user", "show", "-p", "ActiveState", "--value", "agent-v.service"],
                                        capture_output=True, text=True, timeout=10)
                if status.returncode != 0 or status.stdout.strip() not in ("inactive", "failed"):
                    GLib.idle_add(self.block_gpt)
                    return
                env = os.environ.copy()
                model = selected
                if model:
                    env["AGENT_V_GPT_MODEL"] = model
                else:
                    env.pop("AGENT_V_GPT_MODEL", None)
                self.execute([AGENT, command], self.gpt_result, None, env, command)
            except (OSError, subprocess.TimeoutExpired):
                GLib.idle_add(self.finish, False, "Không kiểm tra được service.", self.gpt_result, None, None)
        selected = self.model_entry.get_text().strip()
        threading.Thread(target=worker, daemon=True).start()

    def block_gpt(self):
        self.set_busy(False)
        self.notice.set_text("Hãy dừng service tại Tổng quan trước khi quản lý phiên GPT.")
        return False

    def logout(self):
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.QUESTION,
                                   buttons=Gtk.ButtonsType.YES_NO, text="Thu hồi kết nối ChatGPT?")
        response = dialog.run()
        dialog.destroy()
        if response == Gtk.ResponseType.YES:
            self.gpt_action("--gpt-logout")

    def run(self, args, output=None, done=None):
        if LOCAL_PREVIEW and not preview_command_allowed(args):
            self.notice.set_text("Thao tác bị tắt trong chế độ test source.")
            return
        if self.busy:
            return
        self.set_busy(True)
        self.notice.set_text("Đang xử lý…")
        threading.Thread(target=self.execute, args=(args, output, done, None, None), daemon=True).start()

    def execute(self, args, output, done, env, command):
        try:
            result = subprocess.run(args, capture_output=True, text=True, timeout=240 if command == "--gpt-login" else 150 if command in ("--telegram-check", "--telegram-test") else 90, env=env)
            text = result.stdout.strip()
            # Do not show raw stderr: external programs may contain sensitive metadata.
            if result.returncode != 0 and command not in ("--telegram-check", "--telegram-test"):
                text = "Thao tác chưa thành công. Kiểm tra trạng thái hoặc dùng CLI để chẩn đoán."
            GLib.idle_add(self.finish, result.returncode == 0, text, output, done, command)
        except (OSError, subprocess.TimeoutExpired):
            GLib.idle_add(self.finish, False, "Không chạy được tác vụ hoặc đã hết thời gian.", output, None, None)

    def finish(self, ok, text, output, done, command):
        if self.closing:
            return False
        self.set_busy(False)
        self.local_log.append(time.strftime("%H:%M:%S") + (" | OK | Thao tác cục bộ" if ok else " | ERROR | Thao tác cục bộ thất bại"))
        self.show_log()
        if command == "--gpt-models" and ok:
            selected = self.model_entry.get_text()
            self.model.remove_all()
            for slug in text.splitlines():
                if re.fullmatch(r"[A-Za-z0-9._-]{1,128}", slug):
                    self.model.append_text(slug)
            self.model_entry.set_text(selected)
            text = "Đã tải danh sách model. Chọn model và lưu."
        if output is not None:
            output.set_text(text[:4000] or ("Thành công" if ok else "Không thành công"))
        self.notice.set_text("Hoàn thành." if ok else "Thao tác không thành công.")
        if ok and done:
            done()
        return False


if __name__ == "__main__":
    if "--local-preview" in sys.argv:
        home = Path.home()
        try:
            marker = home / ".agent-v-preview"
            info = home.lstat()
            valid = (home.name.startswith("agent-v-preview-") and home.parent.resolve() == Path(tempfile.gettempdir()).resolve()
                     and stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid() and not info.st_mode & 0o077
                     and marker.is_file() and not marker.is_symlink())
        except OSError:
            valid = False
        if not valid:
            raise SystemExit("Dùng scripts/preview-local.py để tạo môi trường test riêng.")
        AGENT = str(Path(__file__).resolve().parents[1] / "target/debug/agent-v")
        if not os.path.isfile(AGENT) or not os.access(AGENT, os.X_OK):
            raise SystemExit("Chưa có debug build; chạy cargo build --locked.")
        LOCAL_PREVIEW = True
    window = Dashboard()
    window.show_all()
    if "--smoke-test" in sys.argv:
        GLib.timeout_add(300, lambda: (Gtk.main_quit(), False)[1])
    else:
        window.monitor_timer = GLib.timeout_add_seconds(10, window.poll_task_events)
        window.queue_timer = GLib.timeout_add_seconds(5, window.poll_queue)
        window.alert_timer = GLib.timeout_add_seconds(15, window.poll_alert_events)
        window.integration_timer = GLib.timeout_add_seconds(30, window.poll_integrations)
        window.service_timer = GLib.timeout_add_seconds(15, window.poll_service)
        GLib.idle_add(lambda: (window.poll_service(), False)[1])
        GLib.idle_add(lambda: (window.scan_integrations(), False)[1])
    Gtk.main()
