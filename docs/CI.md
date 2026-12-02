# Continuous integration

Rust CI chạy trên Ubuntu 24.04 khi push main, pull request hoặc workflow_dispatch.

- Test tất cả targets, Clippy, build release, smoke test CLI --status.
- Kiểm tra định dạng ở chế độ báo cáo cho tới khi chuẩn hóa source.
- Artifact Linux x86_64 gồm binary, Cargo.lock dùng khi build, config mẫu, unit service và SHA256SUMS.
- Không cấp token Telegram hoặc ChatGPT cho runner.
- Không coi kết quả CI là bằng chứng tích hợp Telegram thật hoặc benchmark laptop.

Tải artifact ở https://github.com/VietHann/agent_V/actions, giải nén rồi kiểm tra checksum với sha256sum -c SHA256SUMS. Binary build trên Ubuntu 24.04, không bảo đảm tương thích các distro cũ hơn. Không tự chạy file tải về trước khi xác minh nguồn.

Trong thư mục chứa tar.gz và SHA256SUMS, sau khi xác minh nguồn artifact:

```sh
sha256sum -c SHA256SUMS && tar -xzf agent-v-linux-x86_64.tar.gz
cd agent-v-linux-x86_64
sh scripts/install.sh --prebuilt
```

Gói Debian amd64 được tạo bằng scripts/package-deb.sh, kiểm tra metadata và nội dung bằng dpkg-deb. CI không thực hiện đăng nhập, không khởi động daemon và không sử dụng secrets. Kiểm tra checksum khi tải artifact.
