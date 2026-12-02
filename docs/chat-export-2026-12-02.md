# Agent V — Xuất hội thoại User / Bot

Ngày xuất: 2026-12-02 (Asia/Ho_Chi_Minh).

## Phạm vi

- Chỉ nội dung liên quan dự án Agent V.
- Phần A là tóm tắt bối cảnh các lượt cũ chưa truy xuất được nguyên văn, không phải bản ghi chính xác từng câu.
- Phần B là nội dung User và Bot còn truy xuất được, chuyển các bảng, checklist và thành phần giao diện tương tác sang Markdown. Không bao gồm lời gọi công cụ hoặc dữ liệu riêng tư.
- Tên tài khoản và hostname trong log terminal được ẩn. Trạng thái CI và release trong các phản hồi là trạng thái ở thời điểm phản hồi, không phải báo cáo trạng thái hiện hành.
- Số lượt triển khai/nâng cấp không đồng nghĩa với số chức năng độc lập đã hoàn thành.

## A. Bối cảnh các đợt phát triển trước (tóm tắt, không phải nguyên văn)

**User — yêu cầu đã thống nhất:** Xây dựng Agent V cho Ubuntu, giao diện quản lý cục bộ, giám sát hệ thống, ChatGPT, Telegram, nhận diện ứng dụng, lịch tác vụ, bộ nhớ, SQLite, quản lý quyền và tích hợp có kiểm soát. Triển khai theo nhóm 10 chức năng/lần; commit và push, giữ nguyên version khi phát triển thường xuyên; hạn chế tài liệu Markdown mới, tổng hợp thay đổi khi phát hành.

**Bot — tóm tắt tiến độ đợt 1–16:**

| Đợt | Nội dung phát triển | Commit |
|---:|---|---|
| 1 | Giám sát CPU, RAM, ổ đĩa, GPU, mạng, pin, nhiệt độ, lịch sử tài nguyên | `f81e59d` |
| 2 | Nhận diện ứng dụng, phiên bản, thông báo tác vụ, biểu đồ, theme, onboarding | `41e126c` |
| 3 | Intent tiếng Việt/Anh, nhiều công cụ, đánh giá kết quả, lịch sử hội thoại | `ce8b984` |
| 4 | Tác vụ phụ thuộc, pause/resume, tiến độ, nhập lịch sử, restore metadata | `6971090` |
| 5 | MCP metadata cục bộ, xem trước và tạo chuỗi giám sát, tóm tắt thống kê | `f1110c5` |
| 6 | GPT chat, native function calling preview, tóm tắt chỉ số, GUI và quyền | `4f2bc37` |
| 7 | Metadata phiên bản, nhiều bản cài, workspace và tùy chọn GUI | `f83b88c` |
| 8 | Ngưỡng cảnh báo, lịch sử cảnh báo, kiểm tra database | `5884566` |
| 9 | System Tray có điều kiện, thông báo, nhật ký đã lọc, cập nhật từ GUI | `59bd590` |
| 10 | Đọc chỉ số cục bộ, quản lý lịch, kiểm tra backup, inventory | `4c36ff7` |
| 11 | Recall có giới hạn, tìm kiếm Unicode, selector, độ mới cảnh báo, kiểm thử MCP | `12dfe84` |
| 12 | Local Service, service lock, phục hồi queue, phân trang hội thoại | `b4c9d62` |
| 13 | Chế độ service, chỉnh lịch và tác vụ chờ, coalesce lịch định kỳ | `78cefcd` |
| 14 | Plugin preview, quyền hiển thị MCP, metadata; lỗi compile được sửa đợt 15 | `51c1c04` |
| 15 | Ngữ cảnh hội thoại GPT có giới hạn, kiểm tra dữ liệu trả về, GUI session | `4e23c97` |
| 16 | Kiểm tra input chặt chẽ, preview dữ liệu AI, kiểm tra lại quyền | `9fdf616` |

## B. Hội thoại User / Bot

### Đợt 17

**User:** oke tiếp tục 10 cái tiếp

**Bot:**

## Đợt 17 — Bàn giao công việc và quản lý kết quả

CI đợt 16 đã thành công. Đợt 17 đã triển khai thêm 10 chức năng và cải tiến:

| STT | Chức năng | Trạng thái |
|---:|---|:---:|
| 1 | Giao diện quản lý bàn giao công việc | 🟡 |
| 2 | Lựa chọn AGY Lab, Codex, Claude, Gemini hoặc VS Code | 🟡 |
| 3 | Soạn phiếu yêu cầu công việc | 🟡 |
| 4 | Thiết lập tiêu chí nghiệm thu | 🟡 |
| 5 | Xem trước nội dung phiếu công việc | 🟡 |
| 6 | Sao chép phiếu để bàn giao thủ công | 🟡 |
| 7 | Quản lý trạng thái công việc thủ công | 🟡 |
| 8 | Nhập kết quả từ ứng dụng bên ngoài | 🟡 |
| 9 | Kiểm tra giới hạn và định dạng kết quả | 🟡 |
| 10 | Tạo phiên bàn giao công việc mới | 🟡 |

Trạng thái công việc: DRAFT — Soạn yêu cầu; HANDED_OFF — Đã bàn giao thủ công; REVIEW — Đang kiểm tra kết quả; DONE — Người dùng xác nhận hoàn thành; CANCELLED — Hủy công việc. Trạng thái hiện do người dùng cập nhật.

Tổng tiến độ: 170 lượt triển khai/nâng cấp; 16/17 đợt đã qua CI hoặc sửa lỗi thành công; 1 chờ kiểm thử.

Commit `ccf61d1` đã push; version 1.0.1; 0 file Markdown thay đổi; không release mới; [CI đợt 17](https://github.com/VietHann/agent_V/actions/runs/46878313181).

**Giới hạn:** đây là quy trình bàn giao thủ công, chưa phải tích hợp API hay điều phối đa agent tự động. Nội dung phiếu chỉ giữ trong RAM của GUI.

**Đợt 18:** ưu tiên hoàn thiện chất lượng sản phẩm, kiểm thử GUI, tối ưu tài nguyên và kiểm kê lại các chức năng chưa đạt yêu cầu nghiệm thu.

---

### Đợt 18

**User:** oke tiếp tục 10 cái tiếp

**Bot:**

## Đợt 18 — Tối ưu hiệu năng GUI và trải nghiệm sử dụng

CI đợt 17 đã thành công. Đợt 18 đã triển khai thêm 10 cải tiến:

| STT | Chức năng | Trạng thái |
|---:|---|:---:|
| 1 | Tùy chỉnh chu kỳ cập nhật realtime | 🟡 |
| 2 | Ghi nhớ tùy chọn giám sát realtime | 🟡 |
| 3 | Ghi nhớ tùy chọn cập nhật hàng đợi | 🟡 |
| 4 | Tạm ngừng polling dashboard khi thu nhỏ cửa sổ | 🟡 |
| 5 | Cache lịch sử tài nguyên trong 60 giây | 🟡 |
| 6 | Tùy chỉnh phạm vi biểu đồ tài nguyên | 🟡 |
| 7 | Bật/tắt biểu đồ CPU, RAM, GPU | 🟡 |
| 8 | Duy trì hiển thị realtime khi đọc lịch sử thất bại | 🟡 |
| 9 | Giải phóng timer và kết nối sự kiện khi đóng GUI | 🟡 |
| 10 | Kiểm thử tương tác GUI tự động bằng Xvfb | 🟡 |

Tùy chọn hiệu năng mới: 5 giây (12 lượt lấy mẫu/phút), 15 giây (4 lượt/phút), 30 giây (2 lượt/phút).

Chế độ 30 giây giảm số lượt lấy mẫu realtime khoảng 83% so với chế độ 5 giây. Đây là mức giảm số lần lấy mẫu, chưa phải kết quả benchmark CPU hoặc RAM thực tế.

Tổng tiến độ: 180 lượt triển khai/nâng cấp; 17/18 đợt đã qua CI hoặc sửa lỗi thành công; 1 chờ kiểm thử.

Commit `940abdb` đã push; version 1.0.1; 0 file Markdown thay đổi; không release mới; [CI đợt 18](https://github.com/VietHann/agent_V/actions/runs/46879022115).

**Giới hạn:** chưa benchmark trên laptop thực tế. Điều phối đa agent và tích hợp API coding agent vẫn chưa hoàn thiện. 180 lượt triển khai không đồng nghĩa với 180 chức năng độc lập đã hoàn thành.

**Đợt 19:** ưu tiên tối ưu Rust Core, SQLite, tài nguyên của background service và kiểm thử độ ổn định khi chạy lâu dài.

---

### Đợt 19

**User:** oke tiếp tục 10 cái tiếp

**Bot:**

## Đợt 19 — Tối ưu Rust Core và SQLite

CI đợt 18 đã thành công. Đợt 19 đã triển khai thêm 10 cải tiến:

| STT | Chức năng | Trạng thái |
|---:|---|:---:|
| 1 | Tái sử dụng kết nối SQLite của Task Worker | 🟡 |
| 2 | Tái sử dụng kết nối SQLite của Resource Monitor | 🟡 |
| 3 | Bỏ qua giao dịch ghi khi hàng đợi không có tác vụ cần xử lý | 🟡 |
| 4 | Bỏ qua xử lý lịch định kỳ chưa đến hạn | 🟡 |
| 5 | Hạn chế cập nhật SQLite dư thừa | 🟡 |
| 6 | Tối ưu truy vấn bằng Database Index | 🟡 |
| 7 | Tự điều chỉnh thời gian retry khi SQLite gặp lỗi | 🟡 |
| 8 | Tối ưu chu kỳ lấy mẫu tài nguyên nền | 🟡 |
| 9 | Kiểm tra quyền công cụ trước khi lưu kết quả tác vụ | 🟡 |
| 10 | Kiểm thử kết nối SQLite tái sử dụng và hàng đợi nhàn rỗi | 🟡 |

| Hạng mục | Trước | Sau |
|---|---|---|
| Kết nối database của worker | Mở lại mỗi chu kỳ | Tái sử dụng |
| Hàng đợi trống | Giao dịch ghi định kỳ | Kiểm tra đọc |
| Lịch chưa đến hạn | Mở transaction | Bỏ qua transaction |
| SQLite gặp lỗi | Retry mỗi 3 giây | Backoff tối đa 30 giây |
| Truy vấn lịch sử | Ít index | Bổ sung index |
| Lấy mẫu nền | Sleep sau xử lý | Chu kỳ 60 giây |

Mục tiêu là giảm CPU, I/O ổ đĩa và tài nguyên nền khi Agent V chạy liên tục. Chưa có số liệu benchmark thực tế.

Tổng tiến độ: 190 lượt triển khai/nâng cấp; 18/19 đợt đã qua CI hoặc sửa lỗi thành công; 1 chờ kiểm thử.

Commit `62302f6` đã push; version 1.0.1; 0 file Markdown thay đổi; không release mới; [CI đợt 19](https://github.com/VietHann/agent_V/actions/runs/46879427960).

**Giới hạn:** chưa kiểm thử độ ổn định khi chạy nhiều ngày trên laptop thực tế. Tích hợp API coding agent và điều phối đa agent vẫn chưa hoàn thiện.

**Đợt 20:** ưu tiên kiểm thử tổng thể, benchmark tài nguyên, phát hiện lỗi tiềm ẩn và hoàn thiện các điều kiện nghiệm thu sản phẩm.

---

### Đợt 20

**User:** oke tiếp tục 10 cái tiếp

**Bot:**

## Đợt 20 — Benchmark, phục hồi dữ liệu và kiểm thử nghiệm thu

CI đợt 19 đã thành công. Đợt 20 đã triển khai thêm 10 cải tiến:

| STT | Chức năng | Trạng thái |
|---:|---|:---:|
| 1 | Đo mức sử dụng CPU khi service chạy nhàn rỗi | 🟡 |
| 2 | Đo dung lượng RAM và RAM đỉnh của service | 🟡 |
| 3 | Benchmark tốc độ xử lý hàng đợi | 🟡 |
| 4 | Thống kê dung lượng SQLite, WAL và SHM | 🟡 |
| 5 | Đảm bảo tính nhất quán khi xuất dữ liệu JSON | 🟡 |
| 6 | Tự kiểm tra tính toàn vẹn backup sau khi tạo | 🟡 |
| 7 | Kiểm tra quyền sở hữu file backup | 🟡 |
| 8 | Phát hiện và từ chối backup bị hỏng khi khôi phục | 🟡 |
| 9 | Đảm bảo tính nhất quán khi dọn dữ liệu hết hạn | 🟡 |
| 10 | Kiểm thử tự động backup, restore và bảo mật dữ liệu xuất | 🟡 |

Các chỉ số benchmark mới: CPU Idle, RAM Usage, Peak RAM, Task Latency (8 tác vụ), Database Size và WAL Size.

Benchmark đã được tích hợp vào CI. Chưa có kết quả đo nên chưa thể kết luận mức sử dụng tài nguyên thực tế.

Tổng tiến độ: 200 lượt triển khai/nâng cấp; 19/20 đợt đã qua CI hoặc sửa lỗi thành công; 1 chờ kiểm thử.

Commit `3e35ce4` đã push; version 1.0.1; 0 file Markdown thay đổi; không release mới; [CI đợt 20](https://github.com/VietHann/agent_V/actions/runs/46879913870).

**Giới hạn:** 95% ở trên là tỷ lệ các đợt đã qua CI hoặc được sửa lỗi thành công, không phải tỷ lệ hoàn thành sản phẩm. Benchmark trên laptop thực tế, tích hợp coding agent và điều phối đa agent vẫn chưa nghiệm thu.

**Đợt 21:** ưu tiên hoàn thiện các chức năng cốt lõi còn thiếu và đối chiếu lại danh sách 122 chức năng ban đầu, tránh phát triển lan man các tính năng phụ.

---

### Đợt 21

**User:** oke tiếp tục 10 cái tiếp

**Bot:**

## Đợt 21 — Hoàn thiện bộ điều phối công cụ

CI đợt 20 đã thành công, bao gồm kiểm thử phục hồi dữ liệu và benchmark background service.

| Chỉ số | Kết quả |
|---|---:|
| CPU khi nhàn rỗi | 0,0% |
| RAM khi nhàn rỗi | 10,55 MiB |
| RAM đỉnh | 11,02 MiB |
| Xử lý 8 tác vụ | 11,06 giây |

Đây là số liệu thực tế từ GitHub Actions, sử dụng debug build ở chế độ Local Service, với khoảng đo nhàn rỗi 6 giây. Chưa bao gồm GUI, GPT hay Telegram và chưa đại diện cho hiệu năng trên laptop của bạn.

### 10 cải tiến đã triển khai

| STT | Chức năng | Trạng thái |
|---:|---|:---:|
| 1 | Phân tích và lập kế hoạch giám sát cục bộ | 🟡 |
| 2 | Xem trước quyền của từng công cụ trong kế hoạch | 🟡 |
| 3 | Điều phối công cụ theo chế độ tuần tự | 🟡 |
| 4 | Điều phối tối đa hai công cụ song song | 🟡 |
| 5 | Đo thời gian xử lý từng công cụ | 🟡 |
| 6 | Đánh giá mức độ đầy đủ của kết quả | 🟡 |
| 7 | Xác định các công cụ trả về dữ liệu thiếu | 🟡 |
| 8 | Thống kê số công cụ phải thử lại | 🟡 |
| 9 | Tổng hợp báo cáo đánh giá trực tiếp trong GUI | 🟡 |
| 10 | Kiểm thử tích hợp quy trình điều phối | 🟡 |

Tổng tiến độ: 210 lượt triển khai/nâng cấp; 20/21 đợt đã qua CI hoặc sửa lỗi thành công; 1 chờ kiểm thử.

Commit `4f82a15` đã push; version 1.0.1; 0 file Markdown thay đổi; không release mới; [CI đợt 21](https://github.com/VietHann/agent_V/actions/runs/46880466030).

**Giới hạn:** bộ điều phối mới sử dụng quy tắc cục bộ, chưa phải hệ thống LLM Multi-Agent hoàn chỉnh.

**Đợt 22:** ưu tiên quản lý phiên AI, chất lượng tổng hợp kết quả, kiểm tra lỗi kết nối và hoàn thiện các chức năng còn thiếu trước nghiệm thu.

---

### Đợt 22

**User:** oke tiếp tục 10 cái tiếp khi nào xong thì bảo tôi kiểu để tôi bắt đầu test thực tế á

**Bot:**

## Đợt 22 — Chuẩn bị kiểm thử thực tế trên laptop

CI đợt 21 đã thành công. Đợt 22 đã triển khai thêm 10 cải tiến phục vụ nghiệm thu:

| STT | Chức năng | Trạng thái |
|---:|---|:---:|
| 1 | Chạy GUI trực tiếp từ source mới nhất | 🟡 |
| 2 | Kiểm tra các điều kiện môi trường trước khi chạy | 🟡 |
| 3 | Kiểm tra thư viện GTK3 | 🟡 |
| 4 | Tạo môi trường kiểm thử độc lập | 🟡 |
| 5 | Sử dụng database riêng cho bản test | 🟡 |
| 6 | Khởi động background service thử nghiệm | 🟡 |
| 7 | Bảo vệ service và cấu hình đang sử dụng | 🟡 |
| 8 | Hiển thị thông tin nhận diện bản test | 🟡 |
| 9 | Dọn môi trường thử nghiệm khi đóng | 🟡 |
| 10 | Kiểm thử quy trình chạy từ source trong CI | 🟡 |

Tổng tiến độ: 220 lượt triển khai/nâng cấp; 21/22 đợt đã qua CI hoặc sửa lỗi; 1 chờ CI.

Commit `b539dbc` đã được push lên main. Version vẫn là **1.0.1**, chưa tạo release mới.

[Xem CI đợt 22](https://github.com/VietHann/agent_V/actions/runs/46880982622)

## Khi nào bạn có thể bắt đầu test?

Ngay khi CI đợt 22 chuyển sang **Success**, bạn có thể bắt đầu kiểm thử thực tế giai đoạn 1 bằng bản source:

```bash
git clone https://github.com/VietHann/agent_V.git
cd agent_V
cargo build --locked
/usr/bin/python3 scripts/preview-local.py
```

Bản test này không ghi đè phiên bản đã cài và không thay đổi systemd hiện tại. Dữ liệu thử nghiệm sẽ được dọn khi đóng.

Các chức năng GPT trực tuyến, Telegram, kết nối MCP thật, mở ứng dụng ngoài và Multi-Agent vẫn cần nghiệm thu riêng; chế độ preview chưa kiểm thử được các phần đó.

**Mình đề xuất dừng mở rộng tính năng phụ tại đây.** Chuyển sang giai đoạn kiểm thử, sửa lỗi thực tế và hoàn thiện các chức năng cốt lõi còn thiếu, thay vì cứ tiếp tục tăng số lượng chức năng mà chưa nghiệm thu.

---

### Quyết định chuyển sang kiểm thử

**User:** vậy giờ tiếp ko hay giờ release xong t test á

**Bot:**

**Giờ nên dừng thêm tính năng và chuyển sang kiểm thử thực tế.** Chưa nên release chính thức ngay.

Sau 22 đợt phát triển, tiếp tục viết thêm code mà chưa kiểm thử thực tế sẽ dễ phát sinh lỗi dây chuyền.

1. Hoàn thành phát triển đợt này — 220 lượt triển khai và nâng cấp.
2. Kiểm tra CI cuối cùng — đang chạy.
3. Bạn test thực tế trên laptop — kiểm tra giao diện, chức năng, tốc độ và tài nguyên.
4. Sửa lỗi sau nghiệm thu — hoàn thiện các chức năng còn thiếu.
5. Release v1.1.0 — đóng gói .deb sau khi bạn duyệt.

Mình vừa kiểm tra, [CI đợt 22](https://github.com/VietHann/agent_V/actions/runs/46880982622) vẫn đang chạy.

**Chốt lại: không cần tiếp tục đợt 23 ngay.** Khi CI pass thì bắt đầu test bản source, sau đó sửa lỗi và mới release chính thức.

---

### Phát hành bản test

**User:** nó chạy xong r á bắt đâu release đi để t tải test

**Bot:**

**CI đợt 22 đã PASS.** Agent V đủ điều kiện chuyển sang kiểm thử thực tế.

Mình chọn phát hành bản thử nghiệm **v1.1.0-rc.1 (Pre-release)** để bạn tải file `.deb` về cài, thay vì phải tự build source. Bản chính thức v1.0.1 sẽ được giữ nguyên trên GitHub Releases.

## Trạng thái phát hành

| Hạng mục | Trạng thái |
|---|---|
| Version thử nghiệm | `v1.1.0-rc.1` |
| CI đợt 22 | ✅ Thành công |
| Commit bản RC | `35b1d06` |
| Đóng gói .deb | 🟡 Đang chạy |
| Công bố Pre-release | Chưa hoàn tất |
| Nền tảng | Ubuntu 24.04 AMD64 |

[Xem tiến trình build bản test](https://github.com/VietHann/agent_V/actions/runs/46881713634)

[Trang tải Agent V Releases](https://github.com/VietHann/agent_V/releases)

## Cài đặt sau khi bản RC xuất hiện

Tải file `agent-v_1.1.0~rc.1_amd64.deb` trên trang Releases. Sao lưu dữ liệu Agent V trước vì gói này sẽ thay thế bản đang cài.

```bash
sudo apt install ./agent-v_1.1.0~rc.1_amd64.deb
```

Sau đó mở giao diện:

```bash
agent-v --gui
```

**Chính thức chuyển sang giai đoạn kiểm thử thực tế, không triển khai thêm chức năng mới lúc này.** Bản RC đang được GitHub Actions build và sẽ được công bố nếu toàn bộ kiểm thử trong workflow thành công.

---

### Lỗi cài đặt

**User** (đã ẩn tên tài khoản và hostname):

```text
[user]@[host]:~/download$ sudo apt install ./agent-v_1.1.0~rc.1_amd64.deb
Đang đọc các danh sách gói... Xong
E: Unsupported file ./agent-v_1.1.0~rc.1_amd64.deb given on commandline
[user]@[host]:~/download$
```

**Bot:**

Lỗi này do **file .deb chưa tồn tại trong thư mục ~/download**.

Mình vừa kiểm tra GitHub: workflow đóng gói `v1.1.0-rc.1` đã thất bại, nên bản thử nghiệm chưa được công bố. Hiện GitHub Releases vẫn chỉ có bản v1.0.1.

Nguyên nhân build thất bại là GitHub Actions không tìm thấy thư viện `gir1.2-gtk-3.0`. Không phải lỗi trên laptop của bạn.

Mình đã kích hoạt chạy lại workflow thành công.

- [Theo dõi tiến trình build](https://github.com/VietHann/agent_V/actions/runs/46881713634)
- [Trang tải bản phát hành](https://github.com/VietHann/agent_V/releases)

Khi file .deb thực sự xuất hiện trên Releases, tải về rồi mới chạy lệnh cài đặt. **Hiện tại chưa cần sửa hay cài thêm gì trên laptop.**

---

### Checklist nghiệm thu

**User:** giờ cần tôi test những gì

**Bot:**

Giờ bạn sẽ đóng vai trò **người kiểm thử thực tế (UAT)**. Mục tiêu là kiểm tra Agent V hoạt động trên laptop Ubuntu của bạn có đúng như thiết kế hay không.

Không cần test riêng lẻ cả 220 lượt nâng cấp. Chia thành 10 nhóm chức năng sau.

#### 1. Cài đặt và khởi động
- [ ] Cài file .deb thành công
- [ ] Mở Agent V từ menu Ubuntu
- [ ] Hiển thị đúng version
- [ ] Đóng và mở lại ứng dụng

#### 2. Giao diện (GUI/UX)
- [ ] Chuyển qua tất cả các trang
- [ ] Kiểm tra giao diện có đẹp, dễ hiểu không
- [ ] Kiểm tra nút bấm và nội dung tiếng Việt
- [ ] Chuyển chế độ sáng/tối
- [ ] Thu nhỏ, phóng to cửa sổ

#### 3. Giám sát hệ thống
- [ ] CPU, RAM, Swap
- [ ] GPU và nhiệt độ CPU
- [ ] Pin và sức khỏe pin
- [ ] Dung lượng ổ đĩa
- [ ] Tốc độ mạng
- [ ] Biểu đồ realtime

#### 4. Hiệu năng
- [ ] Kiểm tra RAM của GUI và service
- [ ] Kiểm tra CPU khi không sử dụng
- [ ] Kiểm tra độ mượt khi chuyển trang
- [ ] Để ứng dụng chạy liên tục 30 phút

#### 5. Kết nối ChatGPT
- [ ] Đăng nhập
- [ ] Lấy danh sách model
- [ ] Chọn model
- [ ] Gửi câu hỏi thông thường
- [ ] Hỏi tiếp dựa trên ngữ cảnh
- [ ] Tóm tắt chỉ số hệ thống
- [ ] Đăng xuất

#### 6. Telegram
- [ ] Cấu hình bot
- [ ] Gửi yêu cầu kiểm tra CPU và RAM
- [ ] Kiểm tra tốc độ phản hồi
- [ ] Kiểm tra khi mất mạng rồi kết nối lại

#### 7. Tích hợp ứng dụng
- [ ] Phát hiện Codex CLI
- [ ] Phát hiện Claude Code
- [ ] Phát hiện AGY Lab
- [ ] Phát hiện Gemini CLI
- [ ] Mở ứng dụng desktop đã chọn
- [ ] Chọn workspace
- [ ] Kiểm tra bàn giao công việc thủ công

#### 8. Quản lý tác vụ
- [ ] Tạo tác vụ
- [ ] Kiểm tra độ ưu tiên
- [ ] Chạy nhiều tác vụ giám sát
- [ ] Tạm dừng và tiếp tục
- [ ] Hủy tác vụ
- [ ] Tạo lịch định kỳ

#### 9. Bộ nhớ và dữ liệu
- [ ] Kiểm tra lưu lịch sử
- [ ] Tìm kiếm hội thoại
- [ ] Tạo backup
- [ ] Kiểm tra backup
- [ ] Xuất dữ liệu
- [ ] Kiểm tra khôi phục metadata bằng dữ liệu thử

#### 10. Quyền và độ ổn định
- [ ] Bật/tắt quyền công cụ
- [ ] Kiểm tra công cụ bị tắt không được chạy
- [ ] Kiểm tra trạng thái service
- [ ] Kiểm tra tự khởi động
- [ ] Kiểm tra thông báo và cảnh báo

## Kiểm tra hiệu năng bằng Terminal

```bash
ps -eo pid,comm,%cpu,%mem,rss | grep -E 'agent-v|gui.py'
```

Để so sánh, benchmark trước đó trên GitHub Actions ghi nhận background service sử dụng khoảng 10,55 MiB RAM khi nhàn rỗi. GUI sẽ sử dụng thêm RAM.

## Khi phát hiện lỗi

Bạn không cần viết báo cáo quá cầu kỳ. Chỉ cần gửi theo mẫu:

```text
Chức năng:
Thao tác đã thực hiện:
Kết quả thực tế:
Kết quả mong muốn:
Ảnh chụp màn hình hoặc log lỗi:
```

**Lưu ý:** Multi-Agent tự động, điều khiển coding agent qua API và thực thi MCP chưa hoàn thiện. Không tính những phần này là đã nghiệm thu.

Mình muốn bạn ưu tiên test **giao diện, hiệu năng, ChatGPT và khả năng nhận diện ứng dụng** trước. Đây là những phần quan trọng nhất đối với trải nghiệm sử dụng Agent V hằng ngày.

---

### Yêu cầu xuất hội thoại

**User:** export chat user + bot rep ra đi file .md xong push lên git đi

