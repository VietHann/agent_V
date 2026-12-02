# Nghiên cứu kỹ thuật — 02/12/2026

## GPT: Sign in with ChatGPT

OpenAI công bố quy trình cho ứng dụng open-source chạy local: đăng ký OAuth client động, host ID ổn định, authorization code + PKCE, xác thực ID token bằng JWKS, kiểm tra scope chatgpt.tokens.use.direct và sử dụng Responses API cho tài khoản đủ điều kiện. Đây là phương án ưu tiên, không dùng cookie hoặc endpoint nội bộ.

- [Overview](https://developers.openai.com/siwc/token-sharing-open-source)
- [Sign-in](https://developers.openai.com/siwc/token-sharing-open-source/sign-in)
- [Accounts and sessions](https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions)
- [Models and inference](https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference)
- [Preview limitations](https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations)
- [Codex app-server](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server)

Đăng nhập GPT phải diễn ra trên laptop qua trình duyệt chính thức, không qua Telegram. Cần xác thực state, nonce, PKCE, issuer/audience, chữ ký, thời hạn và scope; giữ token riêng trong kho credentials hệ điều hành; hỗ trợ refresh/revocation và thông báo giới hạn plan. Không tự động chuyển sang API tính phí. Phân loại chỉ trả enum intent, không chạy chuỗi shell hoặc cấp quyền dựa trên nội dung LLM.

Chưa triển khai OAuth trong v0.1; cần xác minh toàn bộ vòng đời bằng tài khoản thật và không ghi credential vào source/log.

## Telegram

[Bot API FAQ](https://core.telegram.org/bots/faq) mô tả long polling và offset. Dùng reqwest + Tokio current-thread thay vì framework đầy đủ cho phạm vi nhỏ ban đầu. Đo thực tế trước khi kết luận về RAM. Telegram bot chat không phải kênh để gửi dữ liệu nhạy cảm.

## Wayland

[XDG Screenshot Portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Screenshot.html) và [security model](https://flatpak.github.io/xdg-desktop-portal/docs/security-model.html) yêu cầu tôn trọng quyền của phiên desktop. Chức năng ảnh chụp chỉ nên hỗ trợ khi người dùng đang có mặt và cho phép rõ ràng, không vượt khóa màn hình. Không sử dụng remote-debugging mở ra mạng.

## AGY Lab / Codex

Không giả định AGY Lab có API công khai. Khảo sát tài liệu chính thức và chỉ dùng giao diện được hỗ trợ. Tác vụ agent nhạy cảm phải được xác nhận tại máy, giới hạn workspace và không bỏ sandbox. Trước khi tự động hóa, kiểm thử từng adapter độc lập.
