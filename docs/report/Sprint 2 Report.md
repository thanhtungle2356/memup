# Báo cáo thực tế triển khai Sprint 2 – Học từ mới & Ôn tập (F1)

**Ngày lập:** 14/12/2026  
**Tài liệu tham chiếu:** `docs/English Daily – Plan Sprint 2 Học từ mới và ôn tập (F1).md` (phiên bản 1.1, gồm 12 quy ước mục 9)  
**Nhánh / Commit mới nhất:** `main` (`be20251`)

---

## 1. Tổng quan trạng thái

- **Hoàn thành code & kiểm thử tự động:** **11/11 task bắt buộc (`T2.1` → `T2.11`)** + 1 commit sửa glob chạy test trên Node 22 cho CI (`be20251`).
- **Chưa triển khai:** `T2.12` (`cli seed-memrise-progress`) — task tùy chọn, theo plan chỉ thực hiện sau khi đã nghiệm thu thực tế `T2.1`–`T2.11`.
- **Chờ nghiệm thu thực tế:** Kiểm thử thủ công trên điện thoại (Chrome Android, Safari iOS), Render và MongoDB Atlas thật (Mục 7 của plan).

---

## 2. Chi tiết các hạng mục đã hoàn thành

| Task | Commit | Nội dung thực tế đã triển khai | File chính |
| --- | --- | --- | --- |
| **T2.1** | `84f1b1c` | Thêm model `Progress` (có `plant_mistakes`), `DailyStats`, mở rộng `AppSettings` (`accent`, `audio_source`, `daily_review_cap`, `session_chunk`) tương thích ngược document Sprint 1; thêm `Word::meaning_display()`; thêm unique index `progress.word_id`, `daily_stats.date` và index `progress.due_at`. | `crates/core/src/models/progress.rs`, `crates/core/src/models/daily_stats.rs`, `crates/core/src/models/settings.rs`, `crates/core/src/models/word.rs`, `crates/core/src/db.rs` |
| **T2.2** | `724ee0a` | Cài đặt module SRS thuần (`LADDER_DAYS = [1, 3, 7, 14, 30, 90]`, `start_of_day_utc`, `plant`, `apply_review` idempotent theo `result_id`, tính hạn mới từ hôm nay, sai giảm 2 cấp tối thiểu 1). | `crates/core/src/srs.rs` |
| **T2.3** | `5b03c3f` | Cài đặt chọn từ gây nhiễu (`build_for` thuần + `load_distractor_candidates` truy vấn 1 lần/lô); lọc bỏ `skip` và từ không có `meaning_display()`, loại trùng từ/lemma/nghĩa, ưu tiên cùng `pos` (bỏ qua nếu từ đích `pos = None`) và `cefr ± 1`. | `crates/core/src/services/distractors.rs` |
| **T2.4** | `8caad61` | Thêm `GET /api/learn/today` (trả đủ lô trừ `skip`/`known`, kèm `ready`, `distractors`, `progress`, `counts`) và `POST /api/learn/plant` (từ chối `400 not_ready` nếu chưa có nghĩa VI, idempotent qua unique index `word_id`, chỉ `$inc daily_stats.planted` khi insert mới). | `crates/server/src/error.rs`, `crates/server/src/service.rs`, `crates/server/src/routes/api.rs`, `crates/server/src/lib.rs` |
| **T2.5** | `b841aae` | Thêm `GET /api/review/due` (lọc `status != skip` trước khi cắt `limit`, giữ cả từ `known` có `progress`) và `POST /api/review/result` (dùng `find_one_and_update` với điều kiện `last_result_id != result_id` để chống đếm đúp `daily_stats`). | `crates/server/src/service.rs`, `crates/server/src/routes/api.rs`, `crates/server/src/lib.rs` |
| **T2.6** | `28e6939` | Cài đặt `compute_streak`, `compute_accuracy` (`null` khi `reviewed = 0`), `count_due_buckets` (`due_now`, `due_tomorrow`) và endpoint `GET /api/stats/today`. | `crates/core/src/services/stats.rs`, `crates/server/src/service.rs` |
| **T2.7** | `09afd2a` | Mở rộng `PUT /api/settings` validate 4 trường mới; gắn `progress` vào `GET /api/words` bằng 1 truy vấn `$in`; thêm `POST /api/words/{id}/known` (xóa `progress`, set `known`) và `POST /api/words/{id}/reset-progress` (xóa `progress`, chỉ đưa về `queued` nếu đang là `learning`). | `crates/server/src/service.rs`, `crates/server/src/routes/api.rs`, `crates/server/src/lib.rs` |
| **T2.8** | `f89c510` | Tạo ES module `web/audio.js`: phát audio Memrise (`referrerpolicy="no-referrer"`, timeout 3s) và tự fallback sang `speechSynthesis` (`en-US`/`en-GB`), theo dõi thao tác chạm cho iOS/Safari, báo khi thiếu voice. | `web/audio.js` |
| **T2.9** | `60da02c` | Tạo engine thuần `web/engine.js` + `Outbox` (`localStorage`, chống trùng `result_id`, retry backoff), thêm `web/package.json`, `web/engine.test.js` (Levenshtein = 1 cho từ `>= 5` ký tự, thử lại 1 lần, degraded mode khi thiếu distractor/TTS) và tích hợp Node 22 vào CI. | `web/engine.js`, `web/engine.test.js`, `web/package.json` |
| **T2.10** | `1c42556` | Xây dựng trang học từ mới `web/learn.html` + `web/learn.js` + CSS: thẻ giới thiệu (nút nghe Memrise/US/UK, nghe câu ví dụ, nút Đã biết / Bỏ qua / Bổ sung lại), luyện tập 4 bước theo nhóm, phím tắt `1–4` & `Enter`, màn tóm tắt cuối nhóm. | `web/learn.html`, `web/learn.js`, `web/app.css` |
| **T2.11** | `e5cad43` | Xây dựng trang ôn tập `web/review.html` + `web/review.js`; nâng cấp `index.html` (thống kê streak/hôm nay/đến hạn, 2 nút CTA Học & Ôn, danh sách từ thu gọn); nâng cấp `words.html` (cột Cấp/Hạn ôn + Reset tiến độ); nâng cấp `settings.html` (4 cài đặt mới). | `web/review.html`, `web/review.js`, `web/index.html`, `web/settings.html`, `web/app.js` |
| **CI Fix** | `be20251` | Sửa glob chạy test frontend trong CI từ `node --test web/` thành `node --test "web/*.test.js"` để tương thích Node 22. | `.github/workflows/ci.yml`, `README.md` |

---

## 3. Kết quả kiểm thử tự động đã xác minh

- **Rust workspace:**
  - `cargo fmt --check`: **Pass**
  - `cargo clippy --workspace -- -D warnings`: **Pass**
  - `cargo test --workspace`: **56/56 tests pass** (`48` unit tests trong `memup-core` + `8` integration tests router Axum trong `server`, không gọi mạng hay MongoDB thật).
- **Frontend engine (`Outbox` & session logic):**
  - `node --test "web/*.test.js"`: **7/7 tests pass** (xác minh trên Node `v18.20.8` local và Node `22` trên GitHub Actions).
- **GitHub Actions CI (nhánh `main`):**
  - Run `49234276845` (commit `be20251`): **Completed / Success** (`https://github.com/thanhtungle2356/memup/actions/runs/49234276845`).

---

## 4. Hạng mục chưa thực hiện / Chờ nghiệm thu thực tế

1. **Nghiệm thu live trên thiết bị & môi trường thật (Mục 7 của plan):**
   - Kiểm tra âm thanh trực tiếp trên Chrome desktop, Chrome Android và Safari iOS (audio Memrise fallback TTS, banner khi thiết bị không có giọng đọc).
   - Chạy trọn vòng học 5 từ mới trên điện thoại → kiểm tra `progress` và `daily_stats` trên MongoDB Atlas → kiểm tra phiên ôn tập ngày hôm sau, streak 2 ngày liên tiếp và kịch bản Render ngủ giữa phiên (`Outbox` đồng bộ lại).
   - Xác nhận log server không có request LLM nào phát sinh trong phiên học hoặc ôn tập.
2. **T2.12 (`cli seed-memrise-progress` — tùy chọn):**
   - Chưa triển khai theo đúng quy tắc plan (chỉ thực hiện sau khi đã nghiệm thu xong `T2.1`–`T2.11`).
