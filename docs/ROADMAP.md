# Phạm vi phát hành

## v0.2 — Trợ lý giám sát

- Telegram Gateway: tin nhắn riêng được xác thực, menu phím, router tiếng Việt.
- System health: CPU, RAM, swap, pin, load, nhiệt độ, uptime.
- Optional ChatGPT OAuth: local browser login, model catalog, bounded read-only classifier.
- Systemd user service, prebuilt tarball, Debian package, GitHub Actions.
- CI commit a38dc25: success; commit mới cần CI riêng.
- Không chạy shell từ xa, không điều khiển desktop từ xa, không chuyển file hoặc màn hình riêng tư qua bot.

## Kiểm thử chấp nhận tại laptop

- Đăng nhập ChatGPT thật, kiểm tra quyền/hạn mức, thu hồi kết nối.
- Bot riêng: kiểm tra /help, /status và từ chối người dùng ngoài allowlist.
- Thử khóa màn hình, mất mạng, restart và suspend; không thay đổi cơ chế bảo mật desktop.
- Đo RSS/CPU khi rảnh, đo thời gian phản hồi. Không coi mục tiêu là benchmark.
- AGY/Codex: dùng giao diện chính thức và tương tác có xác nhận tại máy. Chưa có adapter được xác minh.
