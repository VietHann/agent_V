# Yêu cầu Agent V đã chốt

Mục tiêu: nền tảng mở rộng nhiều ứng dụng, GPT điều phối và tổng hợp, tác vụ ít rủi ro tự động, thao tác nhạy cảm xác nhận cục bộ, auto discovery, adapter, memory quản lý được, queue/scheduler/priority/retry/cancellation, plugin/MCP quyền giới hạn, GUI đầy đủ, SQLite/retention/backup/export, cân bằng tài nguyên.

## Phần triển khai hiện tại (Unreleased)
- SQLite riêng tại ~/.local/state/agent-v/agent-v.sqlite3. File 0600, thư mục 0700. Không lưu token/prompt. Lịch sử cũ tasks.json được giữ riêng, chưa migration. Backup không bao gồm token/config/lịch sử JSON cũ.
- Scheduler chạy mỗi 3 giây khi daemon hoạt động, một tác vụ giám sát mỗi lượt, ưu tiên cao trước, delay một lần hoặc lịch định kỳ 60 giây–30 ngày, tối đa 20 lịch, gộp lượt bị bỏ lỡ khi máy ngủ; timeout 10 giây, tối đa 3 attempts, retry giãn cách và lease recovery. Cancel pending hoặc bỏ kết quả khi đang chạy; không kill process. Không chạy code từ xa.
- Quyền tool mặc định cho phép health; tắt tool chặn cả STATUS tổng hợp. GUI/CLI local quản lý quyền. Lệnh --status trực tiếp tại máy vẫn chỉ đọc, không áp dụng remote policy.
- History metadata chỉ lưu tên tool, timestamp, delivery; tổng hợp thống kê, không phải lịch sử nguyên văn hay LLM summary. Tắt lưu/xóa độc lập; bản backup cũ không bị xóa tự động.
- Retention mặc định 30 ngày, tối đa 2000 observation và 2000 job đã kết thúc; tối đa 100 job hoạt động. Backup/export tạo file riêng 0600, người dùng quản lý bản sao. Chưa có restore GUI.
- GUI dùng CLI cục bộ với argv cố định, chưa IPC/event bus. Alias plugin có thêm/sửa/xóa tại máy; manifest atomic, chỉ tool giám sát, áp dụng ngay cho yêu cầu mới.
- App discovery sẵn có; chưa xác minh AGY/Codex/MCP adapter, native function calling, multi-agent orchestration, desktop permission portal, task dependency hoặc conversation summary.
- Không nâng version hoặc publish khi chưa nghiệm thu.

## CLI (tại máy)
- agent-v --queue
- agent-v --task-add CPU,RAM 0 5 2
- agent-v --task-cancel <id>
- agent-v --task-retry <id>
- agent-v --schedule-add CPU 3600 5 2 / --schedule-list / --schedule-remove <id>
- agent-v --plugin-set /p_pin BATTERY / --plugin-remove /p_pin
- agent-v --policy / --policy-set CPU off
- agent-v --history / --memory on / --memory off / --memory-clear
- agent-v --data-prune 30 / --data-export / --data-backup

## Nghiệm thu
CI: test priority, delay, retry, cancellation, deny tool/composite, GUI smoke, release gate. Tại laptop: scheduler khi service chạy, mất mạng/restart, cancel đồng thời, dữ liệu 0600, backup/retention, resource benchmark, kiểm tra OAuth/Telegram. Không công bố hoàn thành trước khi có kết quả thực tế.
