# Changelog — Agent V

Thay đổi đang phát triển nằm trong Unreleased; không phải thông báo phát hành.

## [Unreleased]

### Added
- SQLite cục bộ: queue giám sát, delayed jobs, priority, retry, cancellation, lease recovery, quyền tool và lịch sử metadata.
- GUI quản lý queue, quyền, retention, export JSON và backup SQLite.
- Lịch giám sát định kỳ có giới hạn, gộp lượt bỏ lỡ, và Plugin Manager cho alias chỉ đọc.
- Trang Giới thiệu, lệnh --about, metadata commit và loại build.
- Hiển thị nội dung và thời điểm phát hành khi kiểm tra cập nhật.

### Changed
- Commit/push chỉ chạy CI kiểm thử; phát hành chỉ khi maintainer xác nhận thủ công.
- Kiểm tra version, release notes, changelog, checksum và tag trước khi xuất bản.
- Không tăng version cho thay đổi nội bộ.

### Known limitations
- Chưa xác minh toàn bộ quy trình update và desktop trên máy thật.
- AGY/Codex mới nhận diện, chưa điều phối prompt; MCP chưa có adapter.

## [1.0.1] - 2026-12-02

- Tự nhận diện AGY/Codex qua PATH và NVM; đã được công bố theo workflow cũ trước khi áp dụng chính sách phát hành thủ công.
- GUI tự quét ứng dụng; không thực thi binary được phát hiện.

## [1.0.0] - 2026-12-02

- Tool registry giám sát giới hạn, memory 5 phút, lịch sử tác vụ 64 bản ghi, alias plugin JSON.
- GUI mở ứng dụng cục bộ qua GNOME.
- CI thành công; chưa nghiệm thu toàn diện trên laptop.

## [0.3.0] - 2026-12-02

- GTK3 management GUI, cấu hình Telegram/GPT, service và cập nhật.

## [0.2.2] - 2026-12-02

- Kiểm tra và cài cập nhật thủ công qua CLI.
