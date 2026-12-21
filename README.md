# memup — English Daily

Web app cá nhân luyện tiếng Anh hằng ngày, chạy trên một service Rust (`axum`) duy nhất kèm MongoDB Atlas M0 (free), Gemini/Groq API (free tier) và giao diện HTML/CSS/JS thuần (không cần bước build frontend).

## Cấu trúc dự án

- `crates/core` — Logic nghiệp vụ, model MongoDB, taxonomy, SRS dùng chung (`SrsState`), lớp LLM (`GeminiProvider`, `GroqProvider`, `LlmRouter`), importer (PREP, Memrise JSON), dịch vụ F1 (gán nhãn, bổ sung lười, sinh từ, chọn lô từ hằng ngày) và F2 (`sentence_check`, `sentence_bank`, `pattern_session`, `pattern_grade`).
- `crates/server` — HTTP server Axum phục vụ `/health`, REST API `/api/...` (bảo vệ bằng HTTP Basic Auth constant-time) và static files trong `web/`.
- `crates/cli` — CLI chạy trên máy cá nhân (`seed-patterns`, `import-prepedu`, `import-memrise`, `label`).
- `web/` — Giao diện mobile-first (`index.html`, `learn.html`, `review.html`, `patterns.html`, `intents.html`, `words.html`, `generate.html`, `settings.html`, `engine.js`, `audio.js`, `app.css`, `app.js`).

## Biến môi trường

Copy `.env.example` thành `.env` và điền thông tin thật (không bao giờ commit `.env` hay thư mục `dumps/`):

```bash
cp .env.example .env
```

Biến bắt buộc cho server: `MONGODB_URI`, `APP_PASSWORD`, và ít nhất một cặp `GEMINI_API_KEY` + `GEMINI_MODEL` hoặc `GROQ_API_KEY` + `GROQ_MODEL`. CLI không bắt buộc `APP_PASSWORD`.

## Chạy local & kiểm thử

```bash
# Kiểm tra format, clippy và toàn bộ unit/integration test (không cần mạng hay Mongo thật)
cargo fmt --check
cargo clippy --workspace -- -D warnings
cargo test --workspace
node --test "web/*.test.js"

# Chạy server local (cần .env hợp lệ)
cargo run -p server
```

## Thứ tự chạy CLI & câu lệnh seed dữ liệu

1. Tải các trang JSON từ Memrise (DevTools → Network → Copy as cURL, tăng `offset` mỗi lần 100 tới khi `hasMorePages: false`) vào `dumps/memrise/` theo tên `<cefr>-<nn>.json` (ví dụ `a1-01.json` … `a1-09.json`).
2. Chạy lần lượt các lệnh seed & import:

```bash
# 1. Seed 7 ý định, 12 mẫu câu nền (level 1, A1-A2) và 24 câu seed
cargo run -p cli -- seed-patterns

# 2. Import từ vựng Memrise từ dumps/memrise/ (chạy trước PREP để ưu tiên cấp độ & audio)
cargo run -p cli -- import-memrise --dir dumps/memrise --dry-run
# Nếu file dump không chứa `counts`/`hasMorePages`, có thể truyền --expected-total để kiểm tra thiếu trang:
# cargo run -p cli -- import-memrise --dir dumps/memrise --expected-total 894 --dry-run
cargo run -p cli -- import-memrise --dir dumps/memrise

# 3. Import ~1000 từ thông dụng từ PREP (không ghi đè từ đã có)
cargo run -p cli -- import-prepedu --dry-run
cargo run -p cli -- import-prepedu
# Hoặc import từ file HTML đã lưu sẵn:
# cargo run -p cli -- import-prepedu --file path/to/prepedu.html

# 4. Gán nhãn CEFR, track, chủ đề bằng AI (lô 50 từ, chạy lại tới khi remaining=0)
cargo run -p cli -- label
# Tuỳ chọn lọc theo nguồn hoặc giới hạn số từ:
# cargo run -p cli -- label --source memrise --limit 500
# cargo run -p cli -- label --source prepedu --limit 1000
```

### Tách `LLM_PRIMARY` giữa CLI gán nhãn (Gemini) và Server (Groq)

Vì `dotenvy` không ghi đè biến môi trường đã truyền sẵn từ shell, có thể dùng cùng một file `.env` (khai báo đủ cả Gemini và Groq) nhưng chọn provider chính khác nhau cho từng tiến trình:

```bash
# Chạy CLI gán nhãn hàng loạt ưu tiên Gemini (fallback sang Groq nếu 429/5xx/timeout):
LLM_PRIMARY=gemini cargo run -p cli -- label

# Chạy server ưu tiên Groq (nhanh cho bổ sung lười / sinh từ; fallback sang Gemini):
LLM_PRIMARY=groq cargo run -p server
```

Trên Render, đặt biến môi trường `LLM_PRIMARY=groq` trên Dashboard (hoặc trong `render.yaml`) để server chạy Groq làm provider chính, trong khi trên máy cá nhân chạy `LLM_PRIMARY=gemini cargo run -p cli -- label` khi cần gán nhãn hàng loạt.

## Triển khai 0đ (MongoDB Atlas + Render)

### 1. MongoDB Atlas (M0 Free)
1. Tạo cluster **M0 (Free)**, chọn AWS region **Singapore**.
2. **Database Access:** tạo user riêng cho app với quyền `readWrite` trên database `english_daily`.
3. **Network Access:** thêm `0.0.0.0/0` (Render free không có IP tĩnh).
4. Copy connection string `mongodb+srv://...` vào `MONGODB_URI`.

### 2. API key LLM (Free tier)
- **Gemini:** tạo key tại Google AI Studio, chọn model flash / flash-lite đang hỗ trợ (`GEMINI_API_KEY`, `GEMINI_MODEL`).
- **Groq:** tạo key tại Groq Console, chọn model đang hỗ trợ (`GROQ_API_KEY`, `GROQ_MODEL`).

### 3. Render (Docker Free)
1. Push repository lên GitHub (CI tại `.github/workflows/ci.yml` sẽ tự kiểm tra).
2. Trên Render: **New → Blueprint**, trỏ tới repo (tự đọc `render.yaml`).
3. Điền các biến bí mật (`sync: false`) trên Render Dashboard: `MONGODB_URI`, `APP_PASSWORD`, `GEMINI_API_KEY`, `GEMINI_MODEL`, `GROQ_API_KEY`, `GROQ_MODEL`.
4. Kiểm tra `https://<service>.onrender.com/health` trả `{"status":"ok"}`, mở `/` yêu cầu Basic Auth, và test `POST /api/dev/llm-ping`.
5. *(Tùy chọn)* Tạo HTTP monitor miễn phí trên UptimeRobot trỏ tới `/health` mỗi 10 phút để giảm cold start.

## Trạng thái hoàn thành & danh sách nghiệm thu live

- **Đã hoàn thành & kiểm chứng offline (17 commit `T0.1` → `T1.9`):**
  - Toàn bộ workspace Rust, config, MongoDB models & indexes, Axum server + Basic Auth, LLM router fallback, Dockerfile, GitHub Actions CI, `render.yaml`.
  - Taxonomy, 12 seed patterns, PREP HTML importer, Memrise JSON importer (đã dry-run thành công với `dumps/memrise/a1-01.json`), AI labeling/enrichment/generator, chọn lô từ hằng ngày 4 tầng, toàn bộ REST API + integration tests, và 4 trang giao diện `web/`.
- **Chờ chủ dự án nghiệm thu live (cần tài khoản/secrets thật):**
  - Điền `.env` thật (MongoDB Atlas + Gemini/Groq keys) và chạy `cargo run -p server` + `POST /api/dev/llm-ping`.
  - Chạy `docker build` / `docker run --env-file .env -p 8080:8080` khi máy có Docker.
  - Chạy chuỗi CLI thật (`seed-patterns`, `import-memrise`, `import-prepedu`, `label`).
  - Push lên GitHub để xác nhận CI xanh và kết nối Render Blueprint.

## Feature 2: Luyện mẫu câu theo ý định (Sprint 3)

### Luồng hoạt động
- **7 ý định giao tiếp** (`intents`) nhóm **12 mẫu câu cấp 1** (`patterns`). Mỗi ngày mở tối đa `new_patterns_per_day` (mặc định `1`) mẫu mới khi đã có ít nhất `min_words_per_new_pattern` (mặc định `3`) từ đã trồng ở F1 có `fit_patterns` chứa mẫu đó.
- **Mở mẫu mới:** hiển thị ý định trước, cấu trúc, ghi chú (`note_vi`), so sánh với mẫu anh em, 2 ví dụ có nút nghe (`audio.js`), rồi luyện 3 bài trồng (`pick_intent`, `fill_blank`, `reorder`) → tạo `pattern_progress` cấp 1 (hạn 00:00 ngày mai giờ Việt Nam).
- **Ôn tập theo cấp SRS (thang 1, 3, 7, 14, 30, 90 ngày dùng chung `SrsState` với F1):**
  - Cấp 1: `pick_intent` · Cấp 2: `fill_blank` · Cấp 3: `reorder` · Cấp 4: `translate` · Cấp 5–6: `compose` hoặc `translate`.
  - Mỗi mẫu đến hạn gồm 2 bài với 2 từ khác nhau; chỉ tính đúng SRS khi cả 2 bài đúng ở lần đầu. Ngày chỉ học mẫu câu vẫn giữ nguyên streak.
- **Sổ lỗi (`mistakes`):** bài `translate`/`compose` sai không hỏi lại ngay trong phiên mà lưu vào `mistakes` để phiên sau hỏi lại bằng câu khác và đánh dấu đã giải quyết khi đúng lần đầu.

### Ngân hàng câu, trần AI & dự phòng khi hết quota
- **Ngân hàng câu (`sentences`):** AI sinh 2 câu mỗi cặp `(word, pattern)` theo batch tối đa 10 từ, kiểm tra bằng code (`sentence_check`: chữ ký regex, từ mục tiêu, độ dài theo CEFR, không lộ đáp án trong `context_vi`) rồi cache vĩnh viễn.
- **Dự phòng 3 tầng khi AI lỗi/hết quota:** (1) câu đã cache trong `sentences` → (2) ví dụ trong `words.examples` chứa từ và khớp chữ ký mẫu → (3) 24 câu ví dụ seed (`source = seed`).
- **Chấm bài bằng AI (`POST /api/patterns/grade`):**
  - `pick_intent`, `fill_blank`, `reorder` chấm 100% bằng code (0 request AI).
  - `translate` kiểm tra khớp đáp án mẫu sau chuẩn hóa trước (`source = exact`, 0 request AI).
  - Trần chấm AI mặc định `ai_grading_daily_cap = 60` lần/ngày (đếm trong `daily_stats.ai_gradings`). Nếu vượt trần, mọi provider lỗi, hoặc quá timeout 45 giây ở client → trả `source = unavailable` kèm đáp án/ví dụ mẫu để người học tự đối chiếu ("Mình đúng" / "Mình sai").

## Nợ kỹ thuật

- **`GET /api/words` (`crates/server/src/service.rs`):** Hiện chạy 6 truy vấn `count_documents` tuần tự cho 6 cấp CEFR để tính `stats_by_cefr`. Hoãn sang đợt tối ưu sau: gộp thành 1 MongoDB aggregation (`$group` theo `$cefr`) để giảm số round-trip trên Atlas M0.
- **`POST /api/mistakes` (`crates/server/src/service.rs`):** Hiện dedup retry ở client (`Outbox` theo `result_id`), chưa lưu `client_event_id` unique trên server cho lỗi tự chấm; có thể bổ sung ở Sprint 4 nếu cần chống trùng tuyệt đối khi mở nhiều tab.
- **`GET /api/patterns/session` & `GET /api/intents` (`crates/server/src/service.rs`):** Nạp danh sách `progress` và `words` vào bộ nhớ để đếm `available_words`; đủ nhanh cho vài nghìn từ cá nhân, có thể chuyển sang aggregation pipeline khi kho từ lớn hơn.
