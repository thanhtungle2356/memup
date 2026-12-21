# English Daily – Plan Auth: Google OAuth và Quản lý phiên

*Phiên bản 1.0 · Phạm vi: Single-user (chủ dự án + vài email dự phòng)*

Thay thế HTTP Basic Auth ([auth.rs](file:///Users/tung/Desktop/memup/crates/server/src/auth.rs)) bằng **Google OAuth 2.0 (Authorization Code + PKCE)** kết hợp danh sách email cho phép (`ALLOWED_EMAILS`) và **Session lưu trong MongoDB**.

---

## 0. Phạm vi và quyết định kiến trúc

| # | Quyết định | Lý do |
| --- | --- | --- |
| 1 | Dùng Google OAuth 2.0 + PKCE thay cho mật khẩu | Không còn mật khẩu để dò; thừa hưởng 2FA/Passkey từ Google; đăng nhập 1 chạm trên mobile |
| 2 | Chặn truy cập bằng `ALLOWED_EMAILS` trong env + Google Cloud **Testing mode** (cắt bỏ luồng "Xin quyền truy cập" & trang duyệt member) | Phạm vi chỉ mình bạn + vài email dự phòng. Email lạ bị từ chối thẳng (`403`), không ghi rác vào MongoDB M0; giảm ~50% khối lượng code |
| 3 | Giữ mô hình **single-user** cho toàn bộ dữ liệu học | Mọi email trong `ALLOWED_EMAILS` dùng chung 1 kho học (`words`, `progress`, `pattern_progress`, `daily_stats`, `settings`), không cần migrate thêm `user_id` |
| 4 | Session lưu MongoDB (`sessions`), lưu `SHA-256(token)` + TTL index | Bền vững qua các lần Render ngủ/restart; lộ DB cũng không lộ token sống; MongoDB tự dọn phiên hết hạn |
| 5 | Chống CSRF bằng `SameSite=Lax` + header `X-Requested-With: memup` / kiểm tra `Origin` | Gọn cho vanilla JS, bảo vệ toàn bộ endpoint ghi (`POST`/`PUT`/`PATCH`/`DELETE`) |
| 6 | Không thêm framework OAuth nặng; chỉ thêm `sha2` và `rand` (tận dụng `reqwest` + `base64` sẵn có) | Luồng Google OAuth2 chỉ gồm 2 HTTP call, dễ mock khi test và biên dịch nhanh trên Render Free |

**Không gồm trong đợt này:** đa người dùng tách dữ liệu (`user_id`), đăng ký/duyệt member, OTP email, TOTP.

---

## 1. Biến môi trường

Cập nhật [config.rs](file:///Users/tung/Desktop/memup/crates/core/src/config.rs), [.env.example](file:///Users/tung/Desktop/memup/.env.example) và [render.yaml](file:///Users/tung/Desktop/memup/render.yaml):

| Biến | Bắt buộc (Server) | Ví dụ / Mặc định | Ghi chú |
| --- | --- | --- | --- |
| `GOOGLE_CLIENT_ID` | Có | `1234...apps.googleusercontent.com` | Từ Google Cloud Console (`sync: false` trên Render) |
| `GOOGLE_CLIENT_SECRET` | Có | `GOCSPX-...` | Từ Google Cloud Console (`sync: false` trên Render) |
| `APP_BASE_URL` | Có | `https://memup.onrender.com` hoặc `http://localhost:8080` | Dùng tạo `redirect_uri` (`{APP_BASE_URL}/auth/google/callback`), check `Origin`, và tự bật cờ `Secure` cho cookie khi bắt đầu bằng `https://` |
| `ALLOWED_EMAILS` | Có | `me@gmail.com,backup@gmail.com` | Danh sách email được phép (không phân biệt hoa/thường, tự trim, bắt buộc có ít nhất 1 email) |
| `SESSION_TTL_DAYS` | Không | `30` (khoảng `1..=90`) | Thời hạn phiên đăng nhập |

- CLI (`memup-cli`) **không** yêu cầu các biến Auth trên (`require_auth: false`).
- Xóa bỏ yêu cầu `APP_USER` / `APP_PASSWORD` khỏi server sau khi chuyển hoàn toàn sang Google OAuth.

---

## 2. Data model & Indexes (`sessions`)

Collection mới: `sessions` trong [db.rs](file:///Users/tung/Desktop/memup/crates/core/src/db.rs).

```json
{
  "_id": "ObjectId",
  "token_hash": "hex(SHA-256(raw_token))",
  "email": "me@gmail.com",
  "name": "Tung",
  "user_agent": "Mozilla/5.0 ...",
  "ip": "203.0.113.10",
  "created_at": "DateTime (UTC)",
  "last_seen_at": "DateTime (UTC)",
  "expires_at": "DateTime (UTC)"
}
```

**Indexes (trong `ensure_indexes`):**
1. `{ "token_hash": 1 }` — `unique: true`
2. `{ "expires_at": 1 }` — `expireAfterSeconds: 0` (MongoDB TTL index tự xóa phiên hết hạn)
3. `{ "email": 1, "created_at": -1 }` — hỗ trợ liệt kê phiên

---

## 3. Luồng OAuth 2.0 + PKCE và các lớp bảo vệ

### 3.1 Luồng đăng nhập
1. Người dùng mở bất kỳ trang HTML nào khi chưa có cookie hợp lệ → server trả `302 Found` tới `/login.html`.
2. Trên `/login.html`, bấm **"Đăng nhập bằng Google"** → `GET /auth/google`:
   - Kiểm tra rate limit theo IP.
   - Sinh `state` (32 byte ngẫu nhiên, base64url) và `code_verifier` (32 byte ngẫu nhiên, base64url).
   - Tính `code_challenge = BASE64URL_NO_PAD(SHA-256(code_verifier))`.
   - Lưu `state` + `code_verifier` vào cookie tạm `memup_oauth` (`HttpOnly; SameSite=Lax; Path=/auth/google/callback; Max-Age=600` + `Secure` nếu HTTPS).
   - Redirect `302` tới `https://accounts.google.com/o/oauth2/v2/auth` với `response_type=code`, `scope=openid email profile`, `code_challenge`, `code_challenge_method=S256`, `state`, `prompt=select_account`.
3. Google gọi về `GET /auth/google/callback?code=...&state=...`:
   - Kiểm tra rate limit theo IP.
   - Đọc và xóa ngay cookie tạm `memup_oauth`; so sánh `state` theo thời gian hằng (`subtle::ConstantTimeEq`). Sai/thiếu → redirect `/login.html?error=invalid_state`.
   - Đổi `code` + `code_verifier` tại `https://oauth2.googleapis.com/token` → lấy `access_token`.
   - Gọi `https://openidconnect.googleapis.com/v1/userinfo` bằng `Bearer {access_token}` → lấy `email`, `email_verified`, `name`.
   - Kiểm tra `email_verified == true` và `email.trim().to_ascii_lowercase()` nằm trong `ALLOWED_EMAILS`. Nếu không → trả `302 /login.html?error=forbidden` (hoặc `403`, **không ghi DB**).
   - Sinh `raw_token` (32 byte CSPRNG, base64url), lưu `Session { token_hash: sha256_hex(raw_token), ... }` vào MongoDB.
   - Set cookie `memup_session={raw_token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={ttl_secs}` (+ `; Secure` nếu `APP_BASE_URL` là `https://`).
   - Redirect `302` về `/`.

### 3.2 Middleware xác thực & phân tách route
- **Public routes (không cần session):**
  - `GET /health`
  - `GET /login.html`, `GET /app.css`
  - `GET /auth/google`, `GET /auth/google/callback`, `POST /auth/logout`
- **Protected API (`/api/*`):**
  - Không có cookie `memup_session` hoặc không tìm thấy `token_hash` còn hạn trong `sessions` → trả `401 Unauthorized` (JSON chuẩn `ApiError::Unauthorized`).
  - Có phiên hợp lệ → gắn `CurrentSession` vào request extensions, cập nhật `last_seen_at` (chỉ update nếu cách lần cập nhật trước > 5 phút để giảm ghi MongoDB).
- **Protected Static HTML (`/*` trừ public):**
  - Chưa đăng nhập → `302 Found` tới `/login.html`.

### 3.3 Chống CSRF cho API ghi
Với mọi request `POST`, `PUT`, `PATCH`, `DELETE` dưới `/api/*` (và `POST /auth/logout`):
- Yêu cầu **ít nhất một** điều kiện hợp lệ (hoặc cả hai khi trình duyệt gửi `Origin`):
  1. Header `X-Requested-With` bằng `"memup"` (tự gắn trong `apiFetch` và `Outbox.flush`).
  2. Nếu có header `Origin`, giá trị phải khớp chính xác origin của `APP_BASE_URL`.
- Thiếu hoặc lệch → trả `403 Forbidden`.

### 3.4 Rate Limiting
- Áp dụng trên `GET /auth/google` và `GET /auth/google/callback`: tối đa **15 request / phút / IP** (in-memory sliding/fixed window trong `Arc<Mutex<...>>`, đủ cho Render `WEB_CONCURRENCY=1`).
- Lấy IP khách từ phần tử đầu của header `X-Forwarded-For` (Render proxy), fallback về peer socket IP. Vượt ngưỡng → trả `429 Too Many Requests`.

---

## 4. API & Giao diện mới

### Endpoints mới
| Method | Path | Auth | Mô tả |
| --- | --- | --- | --- |
| `GET` | `/auth/google` | Public (rate-limited) | Bắt đầu luồng Google OAuth + PKCE |
| `GET` | `/auth/google/callback` | Public (rate-limited) | Xác thực callback, kiểm tra `ALLOWED_EMAILS`, tạo session |
| `POST` | `/auth/logout` | Cookie + CSRF | Xóa phiên hiện tại khỏi MongoDB và xóa cookie |
| `GET` | `/api/me` | Session | `{ email, name, session_id }` |
| `GET` | `/api/sessions` | Session | Danh sách phiên còn hạn (đánh dấu `is_current: true` cho phiên hiện tại) |
| `DELETE` | `/api/sessions/{id}` | Session + CSRF | Thu hồi 1 phiên cụ thể theo `_id` |
| `POST` | `/api/sessions/revoke-others` | Session + CSRF | Xóa toàn bộ phiên khác trừ phiên hiện tại |

### Giao diện (`web/`)
- **`web/login.html` *(mới)*:** Trang đăng nhập tối giản (mobile-first, dùng `app.css`), nút **"Đăng nhập bằng Google"** (`/auth/google`), hiển thị thông báo rõ ràng theo query `?error=forbidden | invalid_state | oauth_failed | expired`.
- **`web/app.js`:**
  - `apiFetch` tự động gắn header `X-Requested-With: memup` cho mọi request ghi.
  - Khi gặp `401`, chuyển hướng `window.location.href = "/login.html?error=expired"`.
  - Thêm nút **"Đăng xuất"** trên thanh điều hướng (`POST /auth/logout` → `/login.html`).
- **`web/engine.js`:**
  - `Outbox.flush` gắn thêm header `X-Requested-With: memup` (vẫn giữ nguyên quy tắc không drop sự kiện khi nhận `401` để sau khi đăng nhập lại sẽ tự đồng bộ tiếp).
- **`web/settings.html`:**
  - Thêm mục **"Phiên đang đăng nhập"**: hiển thị email hiện tại, danh sách phiên (trình duyệt/thiết bị rút gọn, IP, lần dùng gần nhất, nhãn *"Thiết bị này"*), nút **"Thu hồi"** cho từng phiên và **"Đăng xuất các thiết bị khác"**.

---

## 5. Danh sách Task triển khai (`TA.1` → `TA.7`)

Quy tắc giữ nguyên: mỗi task 1 commit, logic thuần có unit test trước khi nối HTTP, không gọi mạng thật trong test (mock Google OAuth client).

### TA.1 – Dependencies, `AppConfig` & model `Session`
- Thêm `sha2` và `rand` vào [Cargo.toml](file:///Users/tung/Desktop/memup/Cargo.toml) và `crates/core/Cargo.toml`.
- Cập nhật `AppConfig` ([config.rs](file:///Users/tung/Desktop/memup/crates/core/src/config.rs)) với `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `APP_BASE_URL`, `ALLOWED_EMAILS`, `SESSION_TTL_DAYS`.
- Tạo `crates/core/src/models/session.rs` (`Session`) và bổ sung `sessions_collection` + `session_index_models()` (unique `token_hash`, TTL `expires_at`, `(email, created_at)`) vào [db.rs](file:///Users/tung/Desktop/memup/crates/core/src/db.rs).
- **DoD:** Unit test config (thiếu `GOOGLE_CLIENT_ID` / `ALLOWED_EMAILS` lỗi rõ; CLI không cần biến auth; normalize & kiểm tra `ALLOWED_EMAILS`); unit test index `sessions` (có `expire_after = 0`).

### TA.2 – Crypto, PKCE & Session Service thuần (`crates/server/src/auth.rs`)
- Viết các hàm thuần: sinh token CSPRNG, `sha256_hex`, tính PKCE `S256` challenge, tạo/xác thực cookie `memup_oauth` & `memup_session` (tự bật `Secure` theo `https://`), kiểm tra `Origin` & `X-Requested-With`, và `IpRateLimiter` (15 req/min/IP).
- Tạo trait `SessionStore` (+ `MongoSessionStore`) và trait `GoogleOAuthClient` (+ `HttpGoogleOAuthClient` dùng `reqwest`) để test hoàn toàn offline.
- **DoD:** Unit test PKCE khớp RFC 7636; `token_hash` không trùng `raw_token`; cookie `Secure` bật/tắt đúng theo `APP_BASE_URL`; CSRF check chặn thiếu header/sai `Origin`; `IpRateLimiter` chặn request thứ 16 và nhả lại sau cửa sổ thời gian.

### TA.3 – OAuth & Session HTTP Endpoints + Middleware
- Cài `GET /auth/google`, `GET /auth/google/callback`, `POST /auth/logout`, `GET /api/me`, `GET /api/sessions`, `DELETE /api/sessions/{id}`, `POST /api/sessions/revoke-others`.
- Thay `basic_auth_middleware` bằng `session_auth_middleware` + `csrf_middleware` trong [lib.rs](file:///Users/tung/Desktop/memup/crates/server/src/lib.rs) và [main.rs](file:///Users/tung/Desktop/memup/crates/server/src/main.rs).
- **DoD:** Integration test với mock `GoogleOAuthClient` + in-memory `SessionStore`:
  - `/health` và `/login.html` public; `/api/*` chưa đăng nhập trả `401`; `/` chưa đăng nhập trả `302 /login.html`.
  - Callback sai `state` bị chặn; `email_verified = false` bị chặn; email ngoài `ALLOWED_EMAILS` bị chặn `403` và không tạo session.
  - Email hợp lệ tạo session (lưu hash), set cookie `HttpOnly; SameSite=Lax`, gọi `/api/me` trả `200`.
  - `POST` không có `X-Requested-With` hoặc sai `Origin` trả `403`.
  - Thu hồi phiên (`DELETE /api/sessions/{id}`) và `POST /auth/logout` làm cookie cũ trả `401` ngay lập tức.

### TA.4 – Frontend Login, CSRF header & 401 redirect
- Tạo `web/login.html`.
- Cập nhật [web/app.js](file:///Users/tung/Desktop/memup/web/app.js) (header `X-Requested-With: memup`, redirect `401` → `/login.html`, nút Đăng xuất trên nav).
- Cập nhật [web/engine.js](file:///Users/tung/Desktop/memup/web/engine.js) + [web/engine.test.js](file:///Users/tung/Desktop/memup/web/engine.test.js) (`Outbox.flush` gửi `X-Requested-With: memup`, test xác nhận header có mặt và không drop khi `401`).
- **DoD:** `node --test web/*.test.js` xanh; `node --check web/app.js` pass.

### TA.5 – UI Quản lý phiên trong `web/settings.html`
- Thêm phần "Phiên đang đăng nhập" gọi `GET /api/sessions`, nút thu hồi từng phiên (`DELETE /api/sessions/{id}`) và nút "Đăng xuất các thiết bị khác" (`POST /api/sessions/revoke-others`).
- **DoD:** Xem và thu hồi được phiên ngay trên giao diện Settings; thu hồi phiên hiện tại tự chuyển về `/login.html`.

### TA.6 – Cập nhật cấu hình deploy & tài liệu
- Cập nhật [.env.example](file:///Users/tung/Desktop/memup/.env.example), [render.yaml](file:///Users/tung/Desktop/memup/render.yaml), [README.md](file:///Users/tung/Desktop/memup/README.md) (bỏ `APP_USER`/`APP_PASSWORD`, thêm 5 biến mới + hướng dẫn cấu hình Google Cloud OAuth Consent Screen chế độ Testing).
- **DoD:** Toàn bộ `cargo fmt --check`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`, `node --test web/*.test.js` xanh.

---

## 6. Checklist cấu hình Google Cloud & nghiệm thu live

1. **Google Cloud Console:**
   - Tạo OAuth Consent Screen (External, chế độ **Testing**) → thêm email chính và các email dự phòng vào **Test Users**.
   - Tạo **OAuth 2.0 Client ID** (Web application):
     - Authorized redirect URIs:
       - `http://localhost:8080/auth/google/callback`
       - `https://<service>.onrender.com/auth/google/callback`
2. **Render Dashboard:**
   - Điền `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `APP_BASE_URL=https://<service>.onrender.com`, `ALLOWED_EMAILS=me@gmail.com,backup@gmail.com`.
3. **Kiểm thử thực tế sau deploy:**
   - Mở trình duyệt ẩn danh → tự chuyển sang `/login.html`, gọi trực tiếp `/api/stats/today` trả `401`.
   - Đăng nhập bằng email ngoài `ALLOWED_EMAILS` → bị chặn, không tạo bản ghi trong `sessions`.
   - Đăng nhập bằng email chính → vào app bình thường, refresh sau khi Render restart vẫn giữ phiên.
   - Mở thêm 1 thiết bị (điện thoại), vào Settings thu hồi phiên máy tính → máy tính tự văng về `/login.html`.
