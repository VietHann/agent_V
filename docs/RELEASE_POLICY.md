# Chính sách phát hành Agent V

## Phát triển hằng ngày

- Commit/push lên main, giữ nguyên version trong Cargo.toml.
- Ghi thay đổi người dùng nhìn thấy vào CHANGELOG.md mục Unreleased.
- CI chạy unit tests, Clippy và GUI smoke test. Không đóng gói .deb, không tạo tag, release hoặc thông báo cập nhật.
- Không tạo phiên bản cho mỗi commit, mỗi lần sửa nội bộ hoặc mỗi lần CI chạy lại.

## Khi chức năng thực sự hoàn thiện

1. Xác định phạm vi và tiêu chí nghiệm thu. Kiểm thử cả các luồng lỗi, quyền hạn và regression; kiểm thử thật nếu tính năng phụ thuộc Ubuntu/Wayland/GPT.
2. Chọn version SemVer: PATCH cho sửa lỗi đã xác minh, MINOR cho tính năng tương thích hoàn thiện, MAJOR cho thay đổi phá vỡ tương thích. Gom các thay đổi liên quan. Không dùng số version thay cho chứng nhận stable.
3. Chuyển mục Unreleased sang mục version có ngày, tăng Cargo.toml đúng một lần, tạo releases/<version>.md theo TEMPLATE.md. Mỗi mục phải chứa nội dung thật, không placeholder. Ghi rõ tính năng, sửa lỗi, tương thích, kiểm thử, giới hạn.
4. Commit/push các tài liệu và code. Kiểm tra CI.
5. Maintainer mở Actions → Agent V CI and Release → Run workflow trên main, bật publish và reviewed, nhập version chính xác. Workflow kiểm tra version tăng, changelog, notes và kiểm thử lại, build, package, checksum.
6. Release được tạo ở trạng thái draft với đủ 3 asset, sau đó công bố. Không ghi đè tag/release đã tồn tại. Nếu thất bại, kiểm tra draft trước khi thử lại; không tự động xóa hoặc thay asset đã phát hành.

Bản RC phải được maintainer duyệt riêng, có tag x.y.z-rc.N và ghi rõ giới hạn nghiệm thu; workflow thủ công công bố dưới dạng prerelease, không thay đổi kênh chính thức. Gói Debian dùng x.y.z~rc.N; tên asset dùng x.y.z.rc.N. Bản chính thức chỉ kiểm tra release chính thức; bản RC đã cài có thể kiểm tra cả RC mới hơn và bản chính thức. GUI/CLI chỉ kiểm tra khi người dùng yêu cầu. Không báo commit, CI artifact hoặc version chưa được công bố. Không tự cài khi chưa có xác nhận. GitHub gửi thông báo cho người theo dõi release theo thiết lập của họ.

## About / thông tin sản phẩm

Tên: Agent V. Mô tả đề xuất cho GitHub About: Lightweight Ubuntu system monitoring and local app management — Rust core, GTK GUI, Telegram and optional GPT.

Topics đề xuất: rust, ubuntu, gtk, telegram-bot, systemd, desktop, system-monitor.

--about hiển thị version build, commit và kênh. "Release candidate" nghĩa là binary được đóng gói theo quy trình release, không tự chứng minh đã phát hành; nguồn xác nhận là GitHub Releases.
