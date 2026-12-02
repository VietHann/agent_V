# Roadmap

## v0.1 — Core giám sát

Mã nguồn: gateway Telegram, allowlist, router, Linux health, user service, tài liệu, unit tests. Cần chạy cargo test và thử trên Ubuntu thật.

## v0.2 — GPT controller

Tích hợp Sign in with ChatGPT chính thức theo tài liệu RESEARCH; xác thực và lưu trữ credential an toàn; model catalog; xử lý stream tới terminal event; giới hạn quota; schema intent cố định; kiểm thử phản hồi bất hợp lệ. Chỉ gửi câu yêu cầu cần phân loại, không gửi secrets hay dữ liệu hệ thống không cần thiết.

## v0.3 — Tác vụ được xác nhận tại máy

Hàng đợi yêu cầu, ứng dụng/workspace cho phép, local review UI, cancellation, audit log tối thiểu. Khảo sát AGY/Codex qua API/CLI được hỗ trợ; không arbitrary shell, không tự nâng quyền, không vô hiệu hóa sandbox. Screenshot qua portal có đồng ý tại máy. Không phát hành adapter chưa xác minh.

## Nghiệm thu

- cargo test, cargo fmt, cargo clippy; kiểm thử với bot riêng và Telegram ID không được phép.
- Đo RSS, CPU idle, thời gian phản hồi; không công bố số liệu giả.
- Kiểm thử khóa màn hình, mất mạng, restart user service và suspend.
- Kiểm tra git không chứa token, password hoặc log cá nhân.
