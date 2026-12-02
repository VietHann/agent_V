# Agent V

Trợ lý Telegram cá nhân cho Ubuntu, ưu tiên Rust nhẹ, tiếng Việt và bảo mật. **v0.1: nền tảng giám sát chỉ đọc**, chưa phải công cụ điều khiển desktop hoàn chỉnh.

## Hiện có trong mã nguồn

- Telegram HTTPS long polling; không cần VPS, webhook hoặc inbound port.
- Chỉ nhận tin nhắn trực tiếp từ Telegram ID được cấu hình; bỏ qua tin chuyển tiếp, nhóm, bot khác và tin cũ hơn 180 giây.
- CPU, RAM, pin, nhiệt độ CPU, load average và uptime qua procfs/sysfs; không gửi danh sách process, file cá nhân hoặc màn hình.
- Lệnh tiếng Việt theo danh sách cố định; yêu cầu ngoài danh sách không thực thi.
- Systemd user service tự khởi động sau đăng nhập khi được bật, tự phục hồi lỗi và mất mạng.
- Unit tests cho phân loại, xác thực và bộ đếm Linux.

## Cài đặt

Có thể tải bản dựng x86_64 từ [GitHub Actions](https://github.com/VietHann/agent_V/actions) sau khi CI thành công. Giải nén ZIP artifact, kiểm tra checksum, giải nén tar.gz rồi vào thư mục `agent-v-linux-x86_64` và chạy `sh scripts/install.sh --prebuilt`. Xem [CI.md](docs/CI.md).

Yêu cầu Ubuntu/Linux, Rust stable và Cargo. Đọc mã nguồn trước khi chạy. Không chạy bằng sudo.

```sh
cargo test
cargo run -- --status
sh scripts/install.sh
```

Tạo bot riêng qua BotFather trong Telegram. Điền token và ID số của chính tài khoản Telegram vào file cục bộ bằng trình soạn thảo:

```sh
chmod 600 ~/.config/agent-v/telegram.env
nano ~/.config/agent-v/telegram.env
systemctl --user enable --now agent-v.service
systemctl --user status agent-v.service
```

Không đưa token lên GitHub, Telegram chat hoặc nhật ký. Không dùng bot chung với người khác. Nếu bot đã có webhook, long polling không hoạt động; dùng bot riêng.

## Lệnh

| Lệnh | Chức năng |
|---|---|
| /help | Trợ giúp |
| /status | Tổng quan |
| /cpu | CPU |
| /ram | RAM |
| /battery | Pin |
| /uptime | Thời gian hoạt động |
| /temp | Nhiệt độ CPU |
| /load | Load average |

Ví dụ: "kiểm tra máy", "máy còn bao nhiêu pin?", "kiểm tra ram".

## Dừng và gỡ

```sh
systemctl --user disable --now agent-v.service
sh scripts/uninstall.sh
```

Cấu hình cục bộ được giữ lại. Có thể thu hồi token bot trong BotFather.

## Giới hạn

Service hoạt động trong khi máy thức và có mạng, kể cả khi khóa màn hình. Không hoạt động khi suspend hoặc tắt nguồn. User service mặc định không bảo đảm chạy trước đăng nhập. Không thay đổi chính sách nguồn điện hay khóa màn hình.

Chưa có đăng nhập GPT, screenshot, tích hợp AGY/Codex, file manager hoặc thao tác ghi. Xem [nghiên cứu](docs/RESEARCH.md) và [kế hoạch](docs/ROADMAP.md).

Chưa có kết quả build/benchmark trên Ubuntu thực tế. Các mục tiêu idle CPU gần 0% và RAM dưới 30 MB là mục tiêu, không phải số đo.
