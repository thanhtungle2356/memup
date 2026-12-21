# memup — English Daily

Web app cá nhân luyện tiếng Anh hằng ngày (Rust Axum + MongoDB Atlas + Gemini/Groq + HTML/CSS/JS thuần, không cần build frontend).

## 1. Yêu cầu môi trường

- **Rust** (stable, edition 2021): cài qua [rustup.rs](https://rustup.rs) (`cargo`, `rustfmt`, `clippy`).
- **Node.js ≥ 18**: chỉ dùng để chạy test frontend (`node --test`), không cần `npm install`.
- **MongoDB Atlas** (M0 Free), **Google Cloud OAuth 2.0 Client** (chế độ Testing), và ít nhất một API key LLM (**Gemini** hoặc **Groq**).

## 2. Cấu hình Google OAuth & `.env`

### 2.1 Tạo Google OAuth 2.0 Client (Testing mode)

1. Mở [Google Cloud Console](https://console.cloud.google.com/) → **APIs & Services → OAuth consent screen**:
   - Chọn **External**, giữ trạng thái **Testing**.
   - Trong mục **Test users**, thêm email chính và các email dự phòng của bạn.
2. Vào **APIs & Services → Credentials → Create Credentials → OAuth client ID**:
   - Application type: **Web application**.
   - **Authorized redirect URIs**:
     - `http://localhost:8080/auth/google/callback`
     - `https://<service>.onrender.com/auth/google/callback` (khi deploy Render)
3. Sao chép **Client ID** và **Client Secret** vào `.env`.

### 2.2 Biến môi trường `.env`

```bash
cp .env.example .env
```

Điền các biến bắt buộc trong `.env` (file `.env` và `dumps/` đã được đưa vào `.gitignore`, không commit lên GitHub):

| Biến | Bắt buộc | Ghi chú |
| --- | --- | --- |
| `MONGODB_URI` | Có | Connection string `mongodb+srv://...` từ MongoDB Atlas |
| `MONGODB_DB` | Không | Mặc định `english_daily` |
| `GOOGLE_CLIENT_ID` | Server | OAuth 2.0 Client ID từ Google Cloud (CLI không cần) |
| `GOOGLE_CLIENT_SECRET` | Server | OAuth 2.0 Client Secret từ Google Cloud (CLI không cần) |
| `APP_BASE_URL` | Server | Ví dụ `http://localhost:8080` hoặc `https://<service>.onrender.com` (tự bật cookie `Secure` khi `https://`) |
| `ALLOWED_EMAILS` | Server | Danh sách email được phép, ngăn cách bởi dấu phẩy (không phân biệt hoa/thường) |
| `SESSION_TTL_DAYS` | Không | Thời hạn phiên đăng nhập, mặc định `30` (khoảng `1..=90`) |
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

> **Note:** Khi khởi động server, `ensure_patterns_seeded` tự động đảm bảo đủ index (bao gồm TTL index cho `sessions`), 7 ý định, 12 mẫu câu và 24 câu seed mà không ghi đè dữ liệu đã tùy chỉnh. Bạn có thể xem và thu hồi các phiên đang đăng nhập trong trang **Lộ trình (`/settings.html`)**.

## 5. Deploy (Docker / Render)

- **Docker local:**
  ```bash
  docker build -t memup .
  docker run --env-file .env -p 8080:8080 memup
  ```
- **Render:** Tạo Blueprint trỏ tới repo (dùng sẵn `render.yaml`), điền các biến `sync: false` (`GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `APP_BASE_URL`, `ALLOWED_EMAILS`, `MONGODB_URI`, `GEMINI_*`, `GROQ_*`) trên Render Dashboard, sau đó kiểm tra `/health` và `/login.html`.
