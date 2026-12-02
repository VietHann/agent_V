# Agent V

Trợ lý Telegram cá nhân cho Ubuntu, ưu tiên Rust nhẹ, tiếng Việt và bảo mật. **v1.0.0: quản lý và giám sát chỉ đọc với GPT tùy chọn**, chưa phải công cụ điều khiển desktop hoàn chỉnh.

## Hiện có trong mã nguồn

- Telegram HTTPS long polling; không cần VPS, webhook hoặc inbound port.
- Chỉ nhận tin nhắn trực tiếp từ Telegram ID được cấu hình; bỏ qua tin chuyển tiếp, nhóm, bot khác và tin cũ hơn 180 giây.
- CPU, RAM, swap, pin, nhiệt độ CPU, load average và uptime qua procfs/sysfs; không gửi danh sách process, file cá nhân hoặc màn hình.
- Lệnh tiếng Việt theo danh sách cố định; menu nút Telegram tại /start hoặc /help. GPT tùy chọn chỉ phân loại yêu cầu chỉ đọc.
- Systemd user service tự khởi động sau đăng nhập khi được bật, tự phục hồi lỗi và mất mạng.
- Unit tests cho phân loại, xác thực và bộ đếm Linux.

## Phát hành và thông tin phiên bản

- [Changelog](CHANGELOG.md) · [Chính sách phát hành](docs/RELEASE_POLICY.md) · [Releases](https://github.com/VietHann/agent_V/releases).
- `agent-v --about` và GUI Giới thiệu hiển thị thông tin build; GitHub Releases là nguồn phiên bản đã công bố.
- Commit thông thường không tăng version và không tự tạo release. Chỉ công bố sau khi duyệt tính năng, kiểm thử và release notes.

## Cài đặt

Tải gói .deb amd64 từ [GitHub Releases](https://github.com/VietHann/agent_V/releases), kiểm tra SHA256 và cài bằng APT. Bản tar.gz cũng có trong release; chỉ bản .deb có GUI được cài vào menu Ubuntu. CI thông thường chỉ kiểm thử mã nguồn, không tạo gói cài mới.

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
| /swap | Bộ nhớ swap |

Ví dụ: "kiểm tra máy", "máy còn bao nhiêu pin?", "kiểm tra ram".

## Dừng và gỡ

```sh
systemctl --user disable --now agent-v.service
sh scripts/uninstall.sh
```

Cấu hình cục bộ được giữ lại. Có thể thu hồi token bot trong BotFather.

## Giới hạn

Service hoạt động trong khi máy thức và có mạng, kể cả khi khóa màn hình. Không hoạt động khi suspend hoặc tắt nguồn. User service mặc định không bảo đảm chạy trước đăng nhập. Không thay đổi chính sách nguồn điện hay khóa màn hình.

Có mã triển khai đăng nhập GPT và phân loại ý định chỉ đọc (chưa xác minh đăng nhập thật). Chưa có screenshot, tích hợp AGY/Codex, file manager hoặc thao tác ghi. Xem [nghiên cứu](docs/RESEARCH.md) và [kế hoạch](docs/ROADMAP.md).

CI đã build thành công commit a38dc25 trên Ubuntu 24.04; bản mới cần vượt qua CI riêng. Chưa benchmark trên laptop thực tế. Các mục tiêu idle CPU gần 0% và RAM dưới 30 MB là mục tiêu, không phải số đo.

## Kết nối ChatGPT (thử nghiệm)

Chỉ thực hiện đăng nhập tại laptop, không thông qua Telegram. Dừng service trước khi thao tác phiên đăng nhập. Không chạy các lệnh này đồng thời với daemon.

```sh
systemctl --user stop agent-v.service
~/.local/bin/agent-v --gpt-login
~/.local/bin/agent-v --gpt-models
~/.local/bin/agent-v --gpt-check
```

Chọn slug từ model catalog, đặt AGENT_V_GPT_MODEL và AGENT_V_GPT=1 trong telegram.env, sau đó khởi động lại service. Chỉ các tin nhắn không phải slash command và không khớp router nội bộ được gửi đến GPT. Không gửi thông tin bí mật trong yêu cầu. GPT chỉ phân loại một trong các chỉ số sức khỏe hệ thống; không có quyền chạy code. Tắt bằng AGENT_V_GPT=0. Có thể thu hồi bằng --gpt-logout (dừng service trước). Tài khoản và usage được quản lý tại ChatGPT Settings → Usage. Phiên được giữ cục bộ với quyền 0600. Mã OAuth này cần kiểm thử với tài khoản đủ điều kiện; không cam kết tương thích tất cả tài khoản/workspace.

## Gói Debian (.deb)

Bản phát hành đã duyệt chứa gói amd64 cho Ubuntu 24.04. Sau khi xác minh nguồn và checksum, có thể cài bằng trình quản lý gói Ubuntu. Gói chỉ cài binary, unit user và config mẫu; không tự đăng nhập, không bật service và không yêu cầu daemon chạy root. Tạo ~/.config/agent-v với quyền 0700, chép mẫu từ /usr/share/agent-v/telegram.env.example với quyền 0600 và cấu hình tại máy. Sau đó daemon-reload và enable user service. Nếu đã cài bằng script, gỡ bản cũ trước để tránh unit và binary bị trùng.

### Chẩn đoán lỗi GPT (v0.2.1)

Dùng `AGENT_V_GPT_MODEL=gpt-6.2-sol agent-v --gpt-check` hoặc chọn một slug thực sự có trong catalog. Lệnh in model, HTTP status, request ID và mã lỗi đã lọc; không in token, nội dung prompt hoặc toàn bộ response. Nếu API báo giới hạn usage, kiểm tra ChatGPT Settings → Usage và không tự động chuyển model hoặc tài khoản để né giới hạn.

## Cập nhật từ v0.2.2

```sh
agent-v --check-update
agent-v --update
```

Chỉ chạy tại terminal trên laptop. Kiểm tra GitHub Releases, so sánh version, hỏi xác nhận, tải .deb, kiểm tra SHA256 digest do GitHub cung cấp và metadata Debian, rồi gọi apt để cài. Không tự chạy cập nhật qua Telegram, không bỏ qua xác nhận hoặc sudo tự động. Phiên GPT và cấu hình user được giữ nguyên. SHA256 từ cùng nguồn GitHub không thay thế chữ ký độc lập; chỉ cài bản phát hành từ repository tin cậy. CI kiểm thử commit trên main, không tự phát hành. Chỉ tăng version và chạy workflow phát hành thủ công khi phạm vi tính năng đã nghiệm thu. Xem docs/RELEASE_POLICY.md. Bản cũ hơn v0.2.2 cần cập nhật thủ công một lần.

## GUI v0.3.0

Sau khi cài .deb, mở Agent V từ menu ứng dụng GNOME hoặc chạy `agent-v --gui`. GTK3/Python hệ thống chỉ được khởi chạy khi mở GUI; Rust daemon không phụ thuộc GTK runtime khi hoạt động. Dashboard đọc CPU/RAM/pin, điều khiển trạng thái user service cục bộ, lưu cấu hình Telegram và chọn model GPT, đăng nhập qua browser, kiểm tra inference và bản cập nhật. Để quản lý phiên GPT, dừng service trước. GUI không hiển thị raw stderr hay token. Cài cập nhật vẫn thực hiện trong terminal với xác nhận. Các adapter AGY/Codex/MCP chưa được triển khai; trang tích hợp chỉ mô tả trạng thái và liên kết tài liệu. GUI hiện được hỗ trợ qua gói Debian, không phải bản tarball. CI có kiểm tra GTK qua Xvfb, chưa thay thế kiểm thử GNOME/Wayland thực tế.

## v1.0.0 — phạm vi phát hành

- Tool engine: registry đóng, kế hoạch tối đa 3 chỉ số, kiểm tra output GPT trước khi thực thi. Dùng định dạng token CSV đã kiểm tra, không phải Responses API native function calling.
- Memory: nhắc lại tác vụ giám sát bằng câu "kiểm tra lại" trong 5 phút; chỉ giữ tên tool trong RAM, không lưu hội thoại.
- Task journal: tối đa 64 bản ghi chỉ chứa ID, tên tool, thời điểm và trạng thái gửi. Tác vụ ngắn chạy tuần tự; không có hủy job dài hoặc chạy coding agent. Bản ghi RUNNING cũ chuyển INTERRUPTED khi daemon khởi động.
- App integration: phát hiện desktop application từ GNOME và mở bằng thao tác GUI cục bộ. Không có API gửi prompt AGY/Codex, MCP runtime hoặc điều khiển từ xa.
- Desktop: kiểm tra loại session/desktop cục bộ; không bypass lock screen.
- Plugin: manifest JSON chỉ chứa alias cho tool có sẵn; không nạp code. Xem docs/V1.md.
- CLI: `agent-v --tools`, `agent-v --tasks`, `agent-v --plugins`; GUI có trang tương ứng.

Phiên bản 1.0.0 là bản phát hành phạm vi giám sát, chưa được chứng nhận stable trên laptop thật và không hoàn thành mọi mục tiêu điều khiển từ xa ban đầu. Xem checklist nghiệm thu trong docs/V1.md.

## Tự nhận diện ứng dụng

`agent-v --integrations` tự quét PATH, ~/.local/bin, ~/.cargo/bin, ~/.npm-global/bin, ~/bin, /usr/local/bin, /usr/bin, /snap/bin và các bản Node trong ~/.nvm/versions/node. Không thực thi binary được phát hiện và không gửi đường dẫn sang Telegram/GPT. GUI tự quét khi mở và có nút quét lại. AGY CLI, AGY Lab và Codex CLI được phân biệt. Phát hiện đường dẫn không có nghĩa đã kết nối API hoặc xác minh version/capability. CLI và GUI vẫn không có adapter gửi prompt từ xa.

## Hướng phát triển đã chốt (Unreleased)

Xem [yêu cầu và nghiệm thu](docs/REQUIREMENTS.md). Bản phát triển thêm SQLite queue cho tác vụ giám sát cục bộ, quyền tool, metadata history, retention, backup/export. Không thay thế bản release hiện hành; chưa phát hành.
