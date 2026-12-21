# memup — English Daily

Web app cá nhân luyện tiếng Anh hằng ngày (Rust Axum + MongoDB Atlas + Gemini/Groq + HTML/CSS/JS thuần, không cần build frontend).

## 1. Yêu cầu môi trường

- **Rust** (stable, edition 2021): cài qua [rustup.rs](https://rustup.rs) (`cargo`, `rustfmt`, `clippy`).
- **Node.js ≥ 18**: chỉ dùng để chạy test frontend (`node --test`), không cần `npm install`.
- **MongoDB Atlas** (M0 Free) và ít nhất một API key LLM (**Gemini** hoặc **Groq**).

## 2. Cấu hình `.env`

```bash
cp .env.example .env
```

Điền các biến bắt buộc trong `.env` (file `.env` và `dumps/` đã được đưa vào `.gitignore`, không commit lên GitHub):

| Biến | Bắt buộc | Ghi chú |
| --- | --- | --- |
| `MONGODB_URI` | Có | Connection string `mongodb+srv://...` từ MongoDB Atlas |
| `MONGODB_DB` | Không | Mặc định `english_daily` |
| `APP_USER` / `APP_PASSWORD` | Server | Tài khoản HTTP Basic Auth (CLI không cần `APP_PASSWORD`) |
| `GEMINI_API_KEY` + `GEMINI_MODEL` | 1 trong 2 LLM | Ví dụ `gemini-2.5-flash-lite` |
| `GROQ_API_KEY` + `GROQ_MODEL` | 1 trong 2 LLM | Ví dụ `llama-3.3-70b-versatile` |
| `LLM_PRIMARY` | Không | `gemini` hoặc `groq` (tự fallback sang provider còn lại khi lỗi) |

## 3. Seed & Import dữ liệu (CLI)

Chạy lần lượt trước khi mở app lần đầu:

```bash
# 1. Seed 7 ý định, 12 mẫu câu cấp 1 và 24 câu ví dụ seed (chạy lại an toàn)
cargo run -p cli -- seed-patterns

# 2. Import từ vựng Memrise (đặt file <cefr>-<nn>.json vào dumps/memrise/)
cargo run -p cli -- import-memrise --dir dumps/memrise --dry-run
cargo run -p cli -- import-memrise --dir dumps/memrise

# 3. Import ~1000 từ thông dụng từ PREP (không ghi đè từ đã có)
cargo run -p cli -- import-prepedu --dry-run
cargo run -p cli -- import-prepedu

# 4. Gán nhãn CEFR, track, chủ đề bằng AI (chạy lặp tới khi remaining=0)
LLM_PRIMARY=gemini cargo run -p cli -- label
```

## 4. Chạy local & kiểm thử

```bash
# Chạy server (mặc định http://localhost:8080, ưu tiên Groq nếu có cả 2 key)
LLM_PRIMARY=groq cargo run -p server

# Kiểm tra format, lint và toàn bộ test (offline, không cần Mongo/mạng thật)
cargo fmt --check
cargo clippy --workspace -- -D warnings
cargo test --workspace
node --test web/*.test.js
```

> **Note:** Khi khởi động server, `ensure_patterns_seeded` tự động đảm bảo đủ index, 7 ý định, 12 mẫu câu và 24 câu seed mà không ghi đè dữ liệu đã tùy chỉnh. Nếu hết quota AI (mặc định trần chấm 60 lần/ngày), app vẫn chạy trọn phiên với chế độ tự đối chiếu.

## 5. Deploy (Docker / Render)

- **Docker local:**
  ```bash
  docker build -t memup .
  docker run --env-file .env -p 8080:8080 memup
  ```
- **Render:** Tạo Blueprint trỏ tới repo (dùng sẵn `render.yaml`), điền các biến `sync: false` (`APP_PASSWORD`, `MONGODB_URI`, `GEMINI_*`, `GROQ_*`) trên Render Dashboard, sau đó kiểm tra `/health`.
