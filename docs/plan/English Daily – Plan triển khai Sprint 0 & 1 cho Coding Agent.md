# English Daily – Plan triển khai Sprint 0 & 1 cho Coding Agent

Dec 10, 2026 · @chuyển đổi đoạn code sau thành js để có thể apply trong postman

Sprint 0 dựng nền móng và deploy lên Render; Sprint 1 xây kho từ vựng có cấp độ CEFR, track thi và chủ đề, lấy từ PREP, file JSON Memrise và AI, rồi cấp 10 từ mới mỗi ngày. Agent làm 17 task theo thứ tự, mỗi task một commit.

## 0. Cách dùng tài liệu và phạm vi

Đây là bản giao việc cho một coding agent (ví dụ Claude Code). Agent làm từng task theo đúng thứ tự, mỗi task một commit, và chỉ coi task là xong khi đạt mọi mục trong phần **DoD** (Definition of Done) của task đó. Gặp chỗ mơ hồ, hoặc tài liệu chính thức của dịch vụ bên ngoài khác với mô tả ở đây, agent dừng lại hỏi chủ dự án thay vì tự đoán.

Sản phẩm là web app cá nhân, một người dùng, luyện tiếng Anh hằng ngày theo vòng lặp: học từ mới kiểu Memrise (F1) → luyện mẫu câu (F2) → chat với AI đóng vai nhân vật phim (F3). Tài liệu này chỉ gồm **Sprint 0** (nền móng, deploy) và **Sprint 1** (kho từ vựng). F1, F2, F3 có tài liệu riêng.

Kết quả cuối Sprint 1: mở app trên điện thoại thấy 10 từ mới của hôm nay, đúng cấp độ và chủ đề đang học, có nghĩa tiếng Việt, ví dụ song ngữ, collocation, và audio người bản xứ nếu từ đến từ Memrise.

## 1. Ràng buộc bắt buộc

1. **Chi phí 0đ.** Hosting: Render free web service. Database: MongoDB Atlas M0. LLM: Gemini API và Groq API ở free tier. Không thêm dịch vụ trả phí nào.
2. **Một service duy nhất.** Axum vừa phục vụ API (`/api/...`) vừa serve file tĩnh của frontend. Không có background worker hay cron, vì Render free không hỗ trợ. Mọi việc "định kỳ" được làm lười, ngay khi có request.
3. **Không có bước build frontend.** Frontend là HTML + CSS + JavaScript thuần trong thư mục `web/`.
4. **Bí mật chỉ nằm trong biến môi trường.** Không commit `.env`, API key, cookie, hay file dump dữ liệu. Có sẵn `.env.example` với giá trị giả.
5. **Không gọi Memrise từ code.** Chủ dự án tự tải dữ liệu Memrise về thành file JSON trên máy (mục 14). CLI chỉ đọc file; không có cookie Memrise nào trong repo hay trên server.
6. **Tiết kiệm quota LLM.** Chỉ gọi AI khi thật sự cần, gom nhiều từ vào một lần gọi, tối đa 1 request LLM chạy đồng thời. Các việc tốn nhiều request (gán nhãn hàng loạt) chạy bằng CLI trên máy, một lần.
7. **App public nhưng chỉ chủ dự án dùng.** Mọi route trừ `/health` được bảo vệ bằng HTTP Basic Auth.
8. **Múi giờ nghiệp vụ:** `Asia/Ho_Chi_Minh`. "Hôm nay" tính theo múi giờ này.

## 2. Tech stack và cấu trúc repository

Rust stable, edition 2021. Agent dùng phiên bản ổn định mới nhất trên crates.io tại thời điểm làm và để `Cargo.lock` cố định chúng.

| Mục đích | Crate |
| --- | --- |
| Web server | `axum`, `tokio` (full), `tower-http` (fs, trace) |
| MongoDB | `mongodb` (driver chính thức, async), `bson` |
| Serialize | `serde`, `serde_json` |
| HTTP client | `reqwest` (feature `json`, `rustls-tls`, tắt default features) |
| Cấu hình | `dotenvy` |
| Lỗi | `thiserror` (thư viện), `anyhow` (binary) |
| Log | `tracing`, `tracing-subscriber` |
| Thời gian | `chrono`, `chrono-tz` |
| Trait async dạng dyn | `async-trait` |
| CLI | `clap` (derive) |
| Parse HTML | `scraper` |
| So sánh mật khẩu | `subtle` (constant-time) |

```
english-daily/
├── Cargo.toml                  # workspace
├── crates/
│   ├── core/                   # logic nghiệp vụ, không phụ thuộc axum
│   │   └── src/
│   │       ├── config.rs
│   │       ├── db.rs           # kết nối, ensure_indexes
│   │       ├── models/         # word.rs, pattern.rs, daily_batch.rs, settings.rs
│   │       ├── taxonomy.rs     # CEFR, track, chủ đề, stopword
│   │       ├── llm/            # mod.rs, gemini.rs, groq.rs, router.rs, json.rs
│   │       ├── services/       # labeling.rs, enrichment.rs, generator.rs, daily.rs
│   │       ├── importers/      # prepedu.rs, memrise.rs
│   │       └── seed/           # patterns.rs
│   ├── server/                 # binary axum: main.rs, routes/, auth.rs, error.rs
│   └── cli/                    # binary chạy trên máy cá nhân
│       └── src/main.rs         # seed-patterns, import-prepedu, import-memrise, label
├── web/                        # index.html, words.html, generate.html, settings.html, app.css, app.js
├── dumps/                      # file JSON Memrise (gitignored)
├── Dockerfile
├── render.yaml
├── .env.example
├── .gitignore                  # .env, target/, dumps/
└── .github/workflows/ci.yml
```

## 3. Biến môi trường

```
# Server
PORT=8080
APP_USER=me
APP_PASSWORD=change-me
RUST_LOG=info
APP_TIMEZONE=Asia/Ho_Chi_Minh

# MongoDB Atlas
MONGODB_URI=mongodb+srv://USER:PASS@cluster0.xxxxx.mongodb.net/?retryWrites=true&w=majority
MONGODB_DB=english_daily

# LLM
LLM_PRIMARY=gemini              # gemini | groq
GEMINI_API_KEY=
GEMINI_MODEL=                   # model flash/flash-lite đang có trong Google AI Studio
GROQ_API_KEY=
GROQ_MODEL=                     # model đang có trong Groq console
LLM_TIMEOUT_SECS=40

# Mặc định lộ trình học (ghi đè được trong trang Cài đặt)
DAILY_NEW_WORDS=10
DEFAULT_TARGET_CEFR=A2
DEFAULT_TRACK=general
```

`config.rs` đọc toàn bộ biến một lần lúc khởi động. Thiếu biến bắt buộc (`MONGODB_URI`, `APP_PASSWORD`, và ít nhất một cặp key + model LLM) thì báo lỗi rõ ràng rồi thoát. Không hard-code tên model trong code. CLI dùng chung `config.rs` nhưng không bắt buộc `APP_PASSWORD`.

## 4. Phân loại từ vựng

Mỗi từ được phân loại theo ba chiều độc lập: `cefr` (độ khó), `tracks` (mục tiêu sử dụng) và `topics` (chủ đề). Ba danh sách giá trị nằm cố định trong `core/src/taxonomy.rs`; giá trị nằm ngoài danh sách (do AI trả về hoặc người dùng gửi lên) đều bị loại. Endpoint `GET /api/taxonomy` trả cả ba danh sách cho frontend.

### Cấp độ CEFR

Thứ tự từ dễ đến khó: A1 < A2 < B1 < B2 < C1 < C2. Hướng dẫn theo cấp được đưa thẳng vào prompt sinh từ và bổ sung từ.

| CEFR | Loại từ nên có | Câu ví dụ |
| --- | --- | --- |
| A1 | Từ cụ thể, hằng ngày, đồ vật, hành động cơ bản | Tối đa 8 từ, hiện tại đơn |
| A2 | Tình huống quen thuộc: mua sắm, đi lại, gia đình | Tối đa 10 từ, có quá khứ đơn |
| B1 | Công việc, du lịch, ý kiến; phrasal verb phổ biến | Tối đa 12 từ |
| B2 | Từ trừu tượng, collocation, idiom thông dụng | Tối đa 15 từ |
| C1 | Học thuật, trang trọng, sắc thái nghĩa | Tối đa 18 từ |
| C2 | Từ hiếm, chính xác, văn phong cao | Tối đa 20 từ |

Cấp độ do AI gán là ước lượng. Cấp độ lấy từ tên file Memrise (mục 8, T1.3) được coi là đáng tin hơn và không bị AI ghi đè.

### Track (mục tiêu sử dụng)

Một từ có thể thuộc nhiều track.

| Track | Ý nghĩa | Cấp độ thường gặp |
| --- | --- | --- |
| `general` | Giao tiếp hằng ngày | A1–B2 |
| `toeic` | Văn phòng, kinh doanh | B1–B2 |
| `ielts` | Học thuật và đời sống | B2–C1 |
| `toefl` | Học thuật, môi trường đại học | B2–C1 |

### Chủ đề

| Mã | Nhãn tiếng Việt |
| --- | --- |
| `daily_life` | Sinh hoạt hằng ngày |
| `food_drink` | Ăn uống |
| `shopping` | Mua sắm |
| `travel` | Du lịch |
| `transport` | Đi lại, phương tiện |
| `home` | Nhà cửa |
| `family_relationships` | Gia đình, quan hệ |
| `work_office` | Công việc, văn phòng |
| `business` | Kinh doanh |
| `money` | Tiền bạc, tài chính |
| `health` | Sức khỏe |
| `education` | Học tập |
| `technology` | Công nghệ |
| `entertainment` | Giải trí, phim ảnh, âm nhạc |
| `sports_hobbies` | Thể thao, sở thích |
| `nature_weather` | Thiên nhiên, thời tiết |
| `emotions_personality` | Cảm xúc, tính cách |
| `society_news` | Xã hội, tin tức |
| `academic` | Học thuật |

### Stopword

Từ chức năng học bằng flashcard gần như vô ích, nên khi import được đặt `status = skip`. So khớp theo `word_key`:

```
a an the and or but if so as than then of to in on at by for with from into upon
up down out off over under about
i me my you your yourself he him his himself she her herself it its itself
we us our they them their themselves this that these those who whom whose which what
be do have will would can could may might should
not no yes yeah
```

Chủ dự án có thể bật lại từng từ trên trang Kho từ.

## 5. Data model MongoDB

### Collection `words`

```json
{
  "_id": "ObjectId",
  "word": "invoice",
  "word_key": "invoice",
  "lemma": "invoice",
  "ipa": "/ˈɪnvɔɪs/",
  "meaning_vi": "hóa đơn",
  "meaning_vi_ai": "hóa đơn (thanh toán)",
  "definition_en": "a list of goods or services with their cost",
  "pos": "noun",
  "examples": [{ "en": "Please send me the invoice.", "vi": "Làm ơn gửi tôi hóa đơn." }],
  "collocations": ["send an invoice", "pay an invoice"],
  "fit_patterns": ["1@1", "10@1"],
  "cefr": "B1",
  "cefr_source": "ai",
  "tracks": ["general", "toeic"],
  "topics": ["work_office", "money"],
  "audio_url": null,
  "source": "prepedu",
  "source_ref": null,
  "source_order": 512,
  "memrise": null,
  "status": "queued",
  "labeled": true,
  "enriched": true,
  "enrich_attempts": 1,
  "created_at": "DateTime",
  "updated_at": "DateTime"
}
```

- `word_key`: chữ thường, trim, gộp khoảng trắng; dùng chống trùng. `lemma`: dạng gốc ("running" → "run"), do AI trả về, dùng chống trùng khi sinh từ.
- `meaning_vi`: nghĩa từ nguồn, hoặc nghĩa AI nếu nguồn không có. `meaning_vi_ai`: nghĩa AI, luôn lưu để tham khảo.
- `definition_en`: định nghĩa tiếng Anh (Memrise có sẵn).
- `cefr_source`: `memrise` | `ai` | `manual`. Chỉ `ai` mới bị ghi đè khi gán nhãn lại.
- `audio_url`: link audio người bản xứ (Memrise). Frontend phát trực tiếp; nếu null hoặc lỗi thì dùng giọng trình duyệt (Sprint 2).
- `source`: `prepedu` | `memrise` | `ai_generated` | `manual`. `source_ref`: id gốc Memrise (`learnableId`), hoặc chuỗi `cefr/track/topic` với từ AI sinh.
- `memrise`: `null`, hoặc `{ learnable_id, file, growth_level, fully_grown, learned, last_answered_at }`.
- `status`: `queued` (chờ học) | `learning` (Sprint 2 dùng) | `known` (đã thuộc từ trước, ví dụ đã học xong trên Memrise) | `skip` (bỏ qua).
- `labeled`: đã có `cefr`, `tracks`, `topics`. `enriched`: đã có đủ ví dụ, collocation, `fit_patterns`.
- `pos`: một trong `noun, verb, adjective, adverb, preposition, conjunction, pronoun, determiner, phrase, other`.

Index: unique `word_key`; `(status, cefr)`; `tracks` (multikey); `topics` (multikey); `source_ref`; `lemma`.

### Collection `patterns`

```json
{ "code": "1@1", "name_vi": "Nêu nhu cầu", "structure": "I need + N / to V",
  "examples": [{ "en": "I need a taxi.", "vi": "Tôi cần một chiếc taxi." }],
  "level": 1, "cefr_range": ["A1", "A2"], "fits_pos": ["noun", "verb"] }
```

Index unique `code`. Hậu tố `@1` nghĩa là mẫu dành cho từ A1–A2; sau này `@2` cho B1, `@3` cho B2. Dữ liệu seed ở mục 12.

### Collection `daily_batches`

```json
{ "date": "2026-12-10", "word_ids": ["ObjectId"], "auto_generated": 0, "created_at": "DateTime" }
```

Index unique `date`. Mở app nhiều lần trong ngày vẫn thấy cùng một lô. `auto_generated` là số lần đã tự sinh thêm từ trong ngày (tối đa 1).

### Collection `settings`

Một document duy nhất `_id: "app"`:

```json
{ "_id": "app", "daily_new_words": 10, "target_cefr": "A2", "track": "general", "focus_topics": ["food_drink", "travel"] }
```

Nếu chưa có document thì dùng giá trị mặc định từ biến môi trường. `focus_topics` rỗng nghĩa là xoay vòng mọi chủ đề.

## 6. Lớp LLM

### Trait

```rust
#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn name(&self) -> &'static str;
    /// Trả về text thô. json_mode = true thì yêu cầu provider trả JSON.
    async fn complete(&self, system: &str, user: &str, json_mode: bool)
        -> Result<String, LlmError>;
}

pub enum LlmError { RateLimited, Timeout, Http(u16, String), BadResponse(String), Config(String) }
```

### GeminiProvider

Dùng endpoint `generateContent` của Gemini API (bản `v1beta`), header `x-goog-api-key`. System prompt đặt vào `systemInstruction`; khi `json_mode` thì đặt `generationConfig.responseMimeType = "application/json"`. Lấy text từ `candidates[0].content.parts[*].text`. Agent đối chiếu tài liệu chính thức hiện hành của Google trước khi code; nếu khác mô tả ở đây thì theo tài liệu chính thức.

### GroqProvider

Dùng endpoint tương thích OpenAI `POST https://api.groq.com/openai/v1/chat/completions`, header `Authorization: Bearer <key>`. Messages gồm `system` và `user`; khi `json_mode` thì thêm `response_format: {"type": "json_object"}` (prompt phải có chữ "JSON"). Lấy text từ `choices[0].message.content`. Cũng đối chiếu tài liệu Groq hiện hành.

### LlmRouter (fallback)

- Thứ tự: `LLM_PRIMARY` trước, provider còn lại sau (nếu có cấu hình).
- Gặp `RateLimited` (HTTP 429), `Timeout` hoặc lỗi 5xx thì chuyển sang provider kế tiếp. Lỗi 4xx khác 429 thì trả lỗi luôn, vì thường do cấu hình sai.
- Một `tokio::sync::Semaphore(1)` đảm bảo chỉ có 1 request LLM tại một thời điểm.
- Log (tracing) tên provider, thời gian, mã lỗi. Không log API key; nội dung prompt chỉ log ở mức debug.

### Helper JSON (`llm/json.rs`)

`parse_json<T: DeserializeOwned>(raw: &str) -> Result<T>`: bỏ code fence nếu có, cắt từ dấu `{` đầu tiên đến `}` cuối cùng, rồi `serde_json::from_str`. Unit test cho: JSON sạch, JSON trong fence, JSON có chữ thừa trước/sau, JSON hỏng.

### Ngân sách request

| Việc | Chạy ở đâu | Số request |
| --- | --- | --- |
| Gán nhãn hàng loạt (T1.4) | CLI trên máy, một lần | Khoảng 1 request / 50 từ; khoảng 20 request cho 1000 từ PREP |
| Bổ sung từ cho lô hằng ngày (T1.5) | Server, lười | 1 request / 10 từ; thường 1 request mỗi ngày |
| Sinh từ theo yêu cầu (T1.6) | Server, khi bấm nút | 1 request mỗi lần |
| Tự sinh thêm khi thiếu từ (T1.7) | Server, lười | Tối đa 1 request mỗi ngày |

CLI gán nhãn nghỉ 5 giây giữa các request và dừng ngay khi mọi provider đều báo `RateLimited`, in ra số từ còn lại để chạy tiếp lần sau.

## 7. Sprint 0 – Nền móng và deploy

### T0.1 Khởi tạo workspace

Tạo cấu trúc mục 2, `.gitignore`, `.env.example`, ba crate rỗng.

**DoD:** `cargo build --workspace` và `cargo clippy --workspace -- -D warnings` không lỗi.

### T0.2 Config

`core::config::AppConfig::from_env()` như mục 3.

**DoD:** Unit test: thiếu `MONGODB_URI` thì trả lỗi có thông điệp rõ ràng.

### T0.3 Kết nối Mongo và index

`core::db::connect(&cfg) -> Database` và `ensure_indexes(&db)` tạo toàn bộ index ở mục 5. Server gọi khi khởi động; chạy lại nhiều lần không lỗi.

**DoD:** Server khởi động thành công với Atlas thật; log ghi "indexes ensured".

### T0.4 Server Axum tối thiểu

- Bind `0.0.0.0:$PORT` (Render cấp `PORT`).
- `GET /health` → `200 {"status":"ok"}`, không cần auth, không chạm DB.
- Middleware Basic Auth (`APP_USER`/`APP_PASSWORD`) cho mọi route còn lại, kể cả file tĩnh; so sánh mật khẩu bằng `subtle` (constant-time).
- Serve thư mục `web/` tại `/` bằng `tower_http::services::ServeDir`.
- Lỗi trả JSON thống nhất: `{"error": {"code": "...", "message": "..."}}`.
- `TraceLayer` để log request.

**DoD:** Mở `/` thì trình duyệt hỏi mật khẩu; đúng mật khẩu thấy trang placeholder; `/health` trả ok mà không cần mật khẩu.

### T0.5 Lớp LLM

Cài đặt đầy đủ mục 6. Route `POST /api/dev/llm-ping` nhận `{"provider": "gemini"|"groq"|null, "prompt": "..."}`, trả `{"provider": "...", "text": "...", "ms": 123}`.

**DoD:** Gọi được cả hai provider bằng key thật. Unit test router: provider chính (mock) trả `RateLimited` thì kết quả đến từ provider phụ; test không gọi mạng.

### T0.6 Dockerfile

Multi-stage: stage build từ image `rust` bản slim, `cargo build --release -p server`; stage runtime từ `debian` bookworm-slim, cài `ca-certificates`, copy binary và `web/`, chạy bằng user không phải root, `CMD ["/app/server"]`. Build dependency trước rồi mới copy source để tận dụng cache (dummy `main.rs` hoặc `cargo-chef`).

**DoD:** `docker build` rồi `docker run --env-file .env -p 8080:8080` chạy được trên máy.

### T0.7 CI (GitHub Actions)

`ci.yml` chạy khi push và PR: `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace`, có cache `~/.cargo` và `target`. Test không phụ thuộc mạng hay Mongo thật.

**DoD:** CI xanh trên nhánh main.

### T0.8 Deploy Render

`render.yaml` khai báo một web service: runtime Docker, plan free, region Singapore, `healthCheckPath: /health`, các biến bí mật để `sync: false` (nhập tay trên dashboard). Nếu build trên Render bị hết bộ nhớ hoặc quá thời gian: thêm workflow build image, đẩy lên GitHub Container Registry, rồi cho Render deploy từ image đó.

**DoD:** `https://<tên>.onrender.com/health` trả ok; `/` yêu cầu mật khẩu; `POST /api/dev/llm-ping` chạy được trên production.

## 8. Sprint 1 – Nhập dữ liệu

### T1.1 Taxonomy và seed mẫu câu

Cài `core/src/taxonomy.rs` theo mục 4: enum `Cefr` (có thứ tự, so sánh được), danh sách track, danh sách chủ đề kèm nhãn tiếng Việt, danh sách stopword, và hàm `normalize_word_key`. Subcommand `cli seed-patterns` upsert 12 mẫu ở mục 12 theo `code`; server cũng tự seed khi collection `patterns` trống.

**DoD:** Unit test: `Cefr::A2 < Cefr::B1`; parse `"b1"` và `"B1"` đều ra `B1`; chủ đề lạ bị loại. Chạy seed 2 lần vẫn đúng 12 document.

### T1.2 Import PREP (`cli import-prepedu`)

Tham số: `--url <URL>` (mặc định `https://prepedu.com/vi/blog/1000-tu-vung-tieng-anh-thong-dung`) hoặc `--file <HTML đã lưu>`; `--dry-run` chỉ in kết quả, không ghi DB.

Quy tắc parse:

1. Duyệt mọi `table` → `tr`, lấy text các ô `td` (trim, gộp khoảng trắng).
2. Bỏ dòng có ít hơn 3 ô, dòng tiêu đề bảng, và dòng chữ cái (ô 2 và ô 3 đều rỗng, ví dụ "A", "B").
3. `word`: chuẩn hóa `"according (to)"` thành `"according to"`.
4. `ipa`: trim; thiếu `/` đầu hoặc cuối thì thêm; bỏ khoảng trắng ngay sau `/` mở và trước `/` đóng.
5. `meaning_vi`: trim, bỏ dấu chấm cuối.
6. `source = prepedu`, `source_order` = thứ tự xuất hiện bắt đầu từ 1, `cefr = null`, `labeled = false`, `enriched = false`.
7. Stopword → `status = skip`; còn lại `queued`.

Ghi DB: upsert theo `word_key` với `$setOnInsert`, không bao giờ ghi đè bản ghi có sẵn. In báo cáo: tổng số dòng, số insert mới, số đã tồn tại, số `skip`. IPA nguồn này có lỗi (ví dụ `start` ghi `/stɑːr/`); không sửa tay, bước bổ sung (T1.5) chuẩn hóa lại.

**DoD:** Unit test parser với đoạn HTML mẫu (có dòng chữ cái, có `according (to)`, có IPA thiếu `/`). Chạy thật được khoảng 1000 từ; chạy lần 2 thì insert mới = 0.

### T1.3 Import Memrise từ file JSON (`cli import-memrise`)

```
cargo run -p cli -- import-memrise --dir dumps/memrise [--dry-run]
```

**Quy ước file.** Mỗi file là nguyên văn một response của API progress Memrise (một trang tối đa 100 từ). Tên file `<cefr>-<số thứ tự 2 chữ số>.json`, ví dụ `a1-01.json` … `a1-09.json`, `a2-01.json`. CLI đọc mọi file khớp regex `^(a1|a2|b1|b2|c1|c2)-\d{2}\.json$` (không phân biệt hoa thường), sắp theo tên; file không khớp thì in cảnh báo và bỏ qua. Cấp độ lấy từ tiền tố tên file.

**Cấu trúc file** (chỉ các trường dùng đến):

```json
{
  "learnables": [{
    "learnableId": "65825360707842",
    "learningElement": "about",
    "definitionElement": "on the subject of",
    "audioUrl": "https://static.memrise.com/.../1.mp3",
    "progress": { "growthLevel": 9, "fullyGrown": true, "learned": true,
                  "lastAnsweredAt": "2026-11-09T16:04:29.000Z" }
  }],
  "hasMorePages": true,
  "counts": { "total": 894, "learned": 80, "markedKnown": 0 }
}
```

Struct Rust dùng `#[serde(rename_all = "camelCase")]`, mọi trường khác bị bỏ qua, `progress` có thể null.

**Kiểm tra tính đầy đủ.** Với mỗi cấp độ: gộp learnable của mọi file, chống trùng theo `learnableId`, so số lượng với `counts.total`; file cuối (theo tên) phải có `hasMorePages = false`. Thiếu thì in cảnh báo rõ (ví dụ "a1: có 800/894 từ, có thể thiếu trang cuối") nhưng vẫn import phần đã có.

**Map sang `words`:**

| Memrise | `words` |
| --- | --- |
| `learningElement` | `word`, `word_key` |
| `definitionElement` | `definition_en` |
| `audioUrl` | `audio_url` |
| `learnableId` | `source_ref`, `memrise.learnable_id` |
| tiền tố tên file | `cefr`, `cefr_source = memrise` |
| tên file | `memrise.file` |
| `progress.growthLevel`, `fullyGrown`, `learned`, `lastAnsweredAt` | `memrise.*` |

Trạng thái: stopword → `skip`; `progress.learned = true` → `known`; còn lại `queued`. Từ mới có `source = memrise`, `labeled = false` (cần thêm track và chủ đề), `enriched = false`, `meaning_vi` rỗng.

**Từ đã tồn tại** (cùng `word_key`, ví dụ đã import từ PREP): không tạo bản ghi mới; chỉ `$set` các trường `definition_en`, `audio_url`, `memrise`, và `cefr` + `cefr_source` (khi `cefr_source` hiện tại khác `manual`). Không đổi `source`, `meaning_vi`, `ipa`, dữ liệu đã bổ sung. Nếu Memrise báo `learned = true` và trạng thái hiện tại là `queued` thì đổi thành `known`.

Báo cáo cuối: theo từng cấp độ, số từ mới, số từ gộp vào bản ghi cũ, số `known`, số `skip`, và cảnh báo thiếu trang.

**DoD:** Unit test với 2 file mẫu nhỏ (có từ trùng giữa 2 file, có stopword, có từ `learned`, có `progress: null`, có một từ trùng PREP trong DB giả lập). Chạy thật với 9 file `a1-*` xong thì kho có khoảng 894 từ cấp A1 (trừ phần trùng), chạy lần 2 không tạo thêm bản ghi.

## 9. Sprint 1 – Gán nhãn và bổ sung bằng AI

Có hai mức xử lý AI khác nhau. **Gán nhãn** chỉ thêm `cefr`, `tracks`, `topics`, rất rẻ (50 từ một request), chạy hàng loạt một lần để lô từ hằng ngày lọc được theo lộ trình. **Bổ sung** thêm toàn bộ nội dung học (nghĩa, IPA chuẩn, ví dụ, collocation, mẫu câu), tốn hơn (10 từ một request), chỉ chạy lười cho từ sắp được học.

### T1.4 Gán nhãn (`services::labeling`, `cli label`)

```
cargo run -p cli -- label [--limit 1000] [--source prepedu|memrise]
```

`label_batch(words) -> LabelReport`:

1. Lấy các từ `labeled = false` và `status` khác `skip`, chia lô 50 từ.
2. Mỗi lô gọi LLM một lần (`json_mode`), prompt ở mục 13.1, gửi kèm `word`, `meaning_vi` hoặc `definition_en`, và `cefr` hiện có (nếu có).
3. Validate từng item: `word` khớp từ đã gửi; `cefr` hợp lệ; `tracks` và `topics` chỉ giữ giá trị có trong taxonomy, `topics` tối đa 2, `tracks` ít nhất 1 (rỗng thì đặt `general`).
4. Ghi DB: `tracks`, `topics`, `labeled = true`; `cefr` chỉ ghi khi `cefr_source` là null hoặc `ai` (giữ nguyên cấp độ từ Memrise hoặc do người dùng sửa).
5. Item thiếu hoặc lỗi thì bỏ qua, lần chạy sau thử lại.

CLI nghỉ 5 giây giữa các lô, dừng khi mọi provider báo `RateLimited`, in tiến độ và số từ còn lại. Server cũng có thể gọi `label_batch` cho số ít từ (ví dụ từ thêm thủ công), nhưng không chạy hàng loạt.

**DoD:** Unit test validate với JSON mock (đủ trường, chủ đề lạ, cefr sai định dạng, từ không có trong lô, từ Memrise có `cefr_source = memrise` không bị đổi cấp). Chạy thật: toàn bộ từ PREP và Memrise `queued` đều `labeled = true` sau một hoặc vài lần chạy.

### T1.5 Bổ sung lười (`services::enrichment`)

`enrich_batch(word_ids) -> EnrichReport`:

1. Lọc các từ `enriched = false` và `enrich_attempts < 3`, chia lô tối đa 10 từ.
2. Mỗi lô gọi LLM một lần (`json_mode`), prompt ở mục 13.2, gửi kèm `word`, IPA hiện có, `meaning_vi`, `definition_en`, `cefr`.
3. Validate từng item: `word` khớp; `pos` hợp lệ; `ipa` bọc trong `/.../`; `examples` có 2 phần tử với `en` và `vi` không rỗng; `fit_patterns` chỉ chứa mã có trong `patterns`; `collocations` tối đa 3.
4. Ghi DB: `pos`, `ipa`, `examples`, `collocations`, `fit_patterns`, `lemma`, `meaning_vi_ai`; `meaning_vi` chỉ ghi khi đang rỗng (từ Memrise); nếu từ chưa `labeled` thì ghi luôn `cefr`, `tracks`, `topics` theo quy tắc T1.4; đặt `enriched = true`.
5. Item lỗi hoặc thiếu thì tăng `enrich_attempts`.
6. Mọi provider lỗi thì không throw: trả report có lỗi; từ vẫn hiển thị được với dữ liệu thô.

**DoD:** Unit test validate với JSON mock (đủ trường, thiếu trường, mã mẫu câu sai, từ lạ). Thử thật 10 từ Memrise: có `meaning_vi`, IPA, 2 ví dụ song ngữ.

## 10. Sprint 1 – Bộ sinh từ và lô từ hằng ngày

### T1.6 Bộ sinh từ AI (`services::generator`)

`generate(cefr, track, topic, count) -> Vec<GeneratedItem>` (count 5–20, mặc định 10):

1. Lấy tối đa 300 `word_key` đã có cùng `cefr` và cùng chủ đề (ưu tiên) để gửi kèm, giúp AI tránh trùng.
2. Gọi LLM một lần với prompt mục 13.3; mỗi item có đủ trường như bổ sung (T1.5) cộng `cefr`, `tracks`, `topics`.
3. Validate như T1.5, thêm: `cefr` trả về lệch quá 1 bậc so với yêu cầu thì loại; `topics` phải chứa chủ đề được yêu cầu (thiếu thì thêm vào); `tracks` phải chứa track được yêu cầu.
4. Loại item có `word_key` hoặc `lemma` đã tồn tại trong `words`.
5. Không lưu DB; trả về để người dùng duyệt.

`accept(items, set_focus)`: lưu item được chọn với `source = ai_generated`, `source_ref = "<cefr>/<track>/<topic>"`, `cefr_source = ai`, `labeled = true`, `enriched = true`, `status = queued`. Nếu `set_focus = true` thì thêm chủ đề vào `settings.focus_topics` (không trùng). Trả `{inserted, skipped_duplicates}`.

**DoD:** Sinh `A2 / general / food_drink` được khoảng 10 từ mới, không trùng kho; chấp nhận 5 từ thì DB có thêm đúng 5 document.

### T1.7 Lô từ mới mỗi ngày (`services::daily`)

`get_or_create_today_batch() -> Vec<Word>`:

1. Tính `date` theo `APP_TIMEZONE`. Đã có `daily_batches` cho ngày đó thì trả đúng các từ trong đó (đọc lại từ `words` để có dữ liệu mới nhất).
2. Chưa có thì chọn N từ (N = `settings.daily_new_words`) trong các từ `status = queued` chưa xuất hiện ở batch nào trước đó, lần lượt theo các tầng ưu tiên dưới đây, tầng trên chưa đủ mới xuống tầng dưới.
3. Nếu sau tầng 4 vẫn thiếu và hôm nay `auto_generated = 0`: gọi `generate` với `target_cefr`, `track`, và chủ đề trong `focus_topics` (hoặc toàn bộ chủ đề nếu rỗng) đang có ít từ `queued` nhất; tự `accept` tất cả item hợp lệ (không cần duyệt); tăng `auto_generated`; chọn tiếp từ kết quả. Lỗi thì bỏ qua, trả số từ đã có.
4. Lưu batch, gọi `enrich_batch` cho các từ chưa bổ sung, rồi trả kết quả. Bổ sung lỗi vẫn trả từ.
5. Hai request đồng thời: unique index trên `date` chặn bản thứ hai; request thua đọc lại batch đã có.

| Tầng | Điều kiện |
| --- | --- |
| 1 | `cefr = target_cefr`, `tracks` chứa `track`, `topics` giao với `focus_topics` (bỏ qua tầng này nếu `focus_topics` rỗng) |
| 2 | `cefr = target_cefr`, `tracks` chứa `track` |
| 3 | `cefr` thấp hơn `target_cefr` (lấp lỗ hổng), track bất kỳ |
| 4 | `cefr = target_cefr`, track bất kỳ |

Từ chưa `labeled` không được chọn (tránh lẫn cấp độ). Trong cùng một tầng, sắp theo nguồn `memrise` → `ai_generated` → `manual` → `prepedu`, rồi theo `source_order` hoặc `created_at` tăng dần. Hàm chọn tầng viết thành logic thuần (nhận danh sách ứng viên, trả danh sách được chọn) để unit test không cần DB.

**DoD:** Unit test hàm chọn: đủ từ ở tầng 1; thiếu phải xuống tầng 2–4 đúng thứ tự; sắp đúng theo nguồn; không chọn lại từ đã ở batch cũ; không chọn từ chưa gán nhãn. Gọi API hai lần trong cùng ngày nhận cùng danh sách. Kho hết từ khớp lộ trình thì tự sinh thêm đúng một lần trong ngày.

## 11. Sprint 1 – API và giao diện

### T1.8 API

Mọi route trừ `/health` yêu cầu Basic Auth. Body và response là JSON.

| Method | Path | Mô tả |
| --- | --- | --- |
| GET | `/health` | `{"status":"ok"}` |
| POST | `/api/dev/llm-ping` | Kiểm tra LLM (T0.5) |
| GET | `/api/taxonomy` | `{cefr: [...], tracks: [...], topics: [{code, label_vi}]}` |
| GET | `/api/today/words` | Lô từ hôm nay (T1.7) |
| GET | `/api/words` | Query: `source`, `status`, `cefr`, `track`, `topic`, `labeled`, `enriched`, `q`, `page` (mặc định 1), `page_size` (mặc định 50, tối đa 200) → `{items, total, page}` |
| POST | `/api/words` | Thêm thủ công `{word, meaning_vi?, ipa?, cefr?}`; `source = manual`; nếu có `cefr` thì `cefr_source = manual`; tự gọi `label_batch` cho từ này |
| PATCH | `/api/words/:id` | Sửa `status`, `meaning_vi`, `ipa`, `examples`, `cefr` (đặt `cefr_source = manual`), `tracks`, `topics` |
| POST | `/api/words/enrich` | `{ids: [...]}` → `EnrichReport` |
| POST | `/api/generate` | `{cefr, track, topic, count?}` → `{items: [GeneratedItem]}` (không lưu) |
| POST | `/api/generate/accept` | `{items, set_focus}` → `{inserted, skipped_duplicates}` |
| GET | `/api/patterns` | 12 mẫu câu |
| GET | `/api/settings` | `{daily_new_words, target_cefr, track, focus_topics}` |
| PUT | `/api/settings` | Cập nhật các trường trên; `daily_new_words` trong khoảng 1–30; giá trị ngoài taxonomy bị từ chối |

Mã lỗi: `400 bad_request`, `401 unauthorized`, `404 not_found`, `409 conflict`, `502 llm_unavailable` (mọi provider lỗi), `500 internal`.

**DoD:** Test tích hợp cho các handler bằng router Axum và service giả lập (không cần Mongo thật).

### T1.9 Giao diện tối thiểu

HTML/JS thuần, mobile-first, dark mode qua `prefers-color-scheme`, không thư viện frontend. Thanh điều hướng chung ở mọi trang. Mọi lời gọi API có trạng thái loading và thông báo lỗi thân thiện, đặc biệt khi Render vừa thức dậy và request đầu chậm.

| Trang | Nội dung |
| --- | --- |
| `index.html` – Hôm nay | Thẻ từ của lô hôm nay: từ, IPA, loại từ, nhãn CEFR và chủ đề, nghĩa, 2 ví dụ EN/VI, collocation. Từ chưa bổ sung hiện nhãn "đang bổ sung" và nút "Thử lại". Phía trên ghi lộ trình đang học (ví dụ "A2 · general · Ăn uống, Du lịch"). |
| `words.html` – Kho từ | Bảng có bộ lọc nguồn, trạng thái, CEFR, track, chủ đề, ô tìm kiếm; thống kê số từ theo CEFR; mỗi dòng có nút chuyển `skip` ↔ `queued` và sửa nhanh CEFR. |
| `generate.html` – Sinh từ | Ba ô chọn CEFR, track, chủ đề (nhãn tiếng Việt) và số lượng → danh sách gợi ý có checkbox → "Lưu từ đã chọn", ô tick "Thêm vào chủ đề ưu tiên". |
| `settings.html` – Lộ trình | Số từ mới mỗi ngày, CEFR mục tiêu, track, chủ đề ưu tiên (chọn nhiều). |

Nút phát âm và phần luyện tập thuộc Sprint 2, chưa làm ở đây.

**DoD:** Trên điện thoại làm được trọn luồng: đặt lộ trình A1 · general → mở Hôm nay thấy 10 từ A1 (ưu tiên từ Memrise) → sinh thêm từ chủ đề Ăn uống → thấy từ mới trong Kho từ.

## 12. Seed 12 mẫu câu

Tất cả ở `level = 1`, `cefr_range = ["A1", "A2"]`. Mỗi mẫu có thêm một ví dụ thứ hai do agent tự viết, cùng cấu trúc, câu ngắn và tự nhiên.

| code | name\_vi | structure | Ví dụ EN | Ví dụ VI | fits\_pos |
| --- | --- | --- | --- | --- | --- |
| 1@1 | Nêu nhu cầu | I need + N / to V | I need a new phone. | Tôi cần một chiếc điện thoại mới. | noun, verb |
| 2@1 | Nêu mong muốn lịch sự | I'd like + N / to V | I'd like a black coffee. | Tôi muốn một ly cà phê đen. | noun, verb |
| 3@1 | Nhờ giúp đỡ | Could you + V…? | Could you help me with this bag? | Bạn có thể giúp tôi với cái túi này không? | verb |
| 4@1 | Xin phép | Can / May I + V…? | May I sit here? | Tôi ngồi đây được không? | verb |
| 5@1 | Nói dự định | I'm going to + V | I'm going to learn to drive. | Tôi định học lái xe. | verb |
| 6@1 | Chia sẻ kế hoạch | I'm + V-ing (tương lai gần) | I'm meeting my friend tonight. | Tối nay tôi sẽ gặp bạn. | verb |
| 7@1 | Nêu việc cần làm | I have to + V | I have to finish this report. | Tôi phải hoàn thành báo cáo này. | verb |
| 8@1 | Đề nghị giúp | Let me + V / Shall I + V? | Let me carry that for you. | Để tôi mang cái đó giúp bạn. | verb |
| 9@1 | Kể chuyến thăm | I visited + place/person | I visited my grandparents last week. | Tuần trước tôi đã thăm ông bà. | noun |
| 10@1 | Kể việc mua sắm | I bought + N | I bought a jacket yesterday. | Hôm qua tôi đã mua một chiếc áo khoác. | noun |
| 11@1 | Kể điểm đến | I went to + place | I went to the market this morning. | Sáng nay tôi đã đi chợ. | noun |
| 12@1 | Phủ định quá khứ | I didn't + V | I didn't bring my umbrella. | Tôi đã không mang ô. | verb |

## 13. Prompt LLM

Ba prompt dùng chung system prompt dưới đây. `{{...}}` là chỗ code điền vào: `{{cefr_guide}}` lấy từ bảng CEFR ở mục 4, `{{tracks}}` và `{{topics}}` lấy từ taxonomy (chỉ mã), `{{patterns_list}}` mỗi dòng dạng `1@1: I need + N / to V`.

**System (chung):**

```
You are an English lexicographer helping a Vietnamese learner.
Return ONLY valid JSON, no markdown, no extra text.
Use American English. Vietnamese translations must be natural Vietnamese, not word-by-word.
Only use values from the allowed lists you are given.
```

### 13.1 Gán nhãn

```
Label each word. Return for each:
- word: exactly as given
- cefr: one of A1, A2, B1, B2, C1, C2 (the level at which learners usually meet the most common sense)
- tracks: 1-3 of [{{tracks}}]
- topics: 1-2 of [{{topics}}]

Words (word | meaning or definition | current cefr if known):
{{words_list}}

JSON shape: {"items": [{"word": "", "cefr": "", "tracks": [], "topics": []}]}
```

### 13.2 Bổ sung

```
Enrich these words for a learner. For each word return:
- word: exactly as given
- lemma: base form
- pos: one of noun, verb, adjective, adverb, preposition, conjunction, pronoun, determiner, phrase, other
- ipa: American IPA wrapped in slashes
- meaning_vi: short Vietnamese meaning of the most common sense
- examples: 2 items {en, vi}, following the level guide for the word's CEFR level;
  prefer sentences that use one of the patterns below when natural
- collocations: 2-3 common collocations
- fit_patterns: codes of patterns below that this word fits naturally (can be empty)
- cefr, tracks, topics: as in the allowed lists

Level guide:
{{cefr_guide}}
Allowed tracks: [{{tracks}}]
Allowed topics: [{{topics}}]
Patterns:
{{patterns_list}}

Words (word | current IPA | meaning_vi | definition_en | cefr):
{{words_list}}

JSON shape: {"items": [ {...}, ... ]}
```

### 13.3 Sinh từ

```
Suggest {{count}} useful English words or short phrases.
Level: {{cefr}} — {{cefr_guide_for_level}}
Track: {{track}}
Topic: {{topic}}
Prefer high-frequency words that a learner at this level really needs for this topic.
Every item must be at level {{cefr}}; do not include easier or harder words.
Do NOT include any of these existing words: {{existing_words}}
For each item return the same fields as the enrichment task:
word, lemma, pos, ipa, meaning_vi, examples (2 items {en, vi}), collocations, fit_patterns, cefr, tracks, topics.

Allowed tracks: [{{tracks}}]
Allowed topics: [{{topics}}]
Patterns:
{{patterns_list}}

JSON shape: {"items": [ {...}, ... ]}
```

Bổ sung và sinh từ dùng chung struct Rust `EnrichedItem` và chung hàm validate (T1.5); gán nhãn dùng struct `LabelItem` riêng.

## 14. Hướng dẫn triển khai và lấy dữ liệu Memrise

Chủ dự án làm các bước này; agent viết sẵn chúng vào `README.md`.

### MongoDB Atlas

1. Tạo cluster **M0 (Free)**, chọn AWS region Singapore (gần Render Singapore và gần Việt Nam).
2. Database Access: tạo user riêng cho app, quyền readWrite trên database `english_daily`, mật khẩu dài và ngẫu nhiên.
3. Network Access: thêm `0.0.0.0/0`, vì Render free không có IP tĩnh.
4. Lấy connection string dạng `mongodb+srv://...` điền vào `MONGODB_URI`.

### API key LLM

1. Gemini: tạo key trong Google AI Studio, chọn model flash hoặc flash-lite đang có, điền `GEMINI_API_KEY` và `GEMINI_MODEL`.
2. Groq: tạo key trong Groq console, chọn model đang có, điền `GROQ_API_KEY` và `GROQ_MODEL`.

### Render

1. Đẩy repo lên GitHub.
2. Render → New → Blueprint, trỏ vào repo (đọc `render.yaml`).
3. Nhập biến bí mật trên dashboard: `MONGODB_URI`, `APP_PASSWORD`, key và model LLM.
4. Chờ build xong, mở `/health`.
5. Tùy chọn: tạo monitor HTTP miễn phí trên UptimeRobot trỏ vào `/health`, chu kỳ khoảng 10 phút, để app không ngủ. Không dùng thì lần mở đầu sau thời gian nghỉ sẽ chậm; đó là hành vi bình thường.

### Lấy dữ liệu Memrise về file JSON

Đăng nhập Memrise trên trình duyệt, copy request API progress (DevTools → Network → Copy as cURL) như đã làm. Chạy tay từng trang, tăng `offset` mỗi lần 100 cho đến khi response có `hasMorePages: false`, và lưu theo quy ước tên ở T1.3:

```
mkdir -p dumps/memrise
# trang 1
curl '<URL ...?offset=0&limit=100>'   <các header đã copy> -o dumps/memrise/a1-01.json
# trang 2
curl '<URL ...?offset=100&limit=100>' <các header đã copy> -o dumps/memrise/a1-02.json
# ... đến a1-09.json (offset=800)
```

Nghỉ vài giây giữa các lần gọi. Cookie chỉ nằm trong lệnh curl trên máy, không ghi vào file nào trong repo. Mở thử một file để chắc chắn đó là JSON chứ không phải trang báo lỗi đăng nhập.

### Thứ tự chạy CLI lần đầu (trên máy)

```
cp .env.example .env                                   # điền MONGODB_URI và key LLM
cargo run -p cli -- seed-patterns
cargo run -p cli -- import-memrise --dir dumps/memrise --dry-run
cargo run -p cli -- import-memrise --dir dumps/memrise
cargo run -p cli -- import-prepedu --dry-run
cargo run -p cli -- import-prepedu
cargo run -p cli -- label                              # chạy lại đến khi báo còn 0 từ
```

Import Memrise trước PREP để từ trùng mang cấp độ và audio của Memrise ngay từ đầu (thứ tự ngược lại vẫn đúng nhờ quy tắc gộp, chỉ tốn thêm thao tác ghi).

## 15. Quy tắc cho agent, ngoài phạm vi và nghiệm thu

### Quy tắc làm việc

1. Làm đúng thứ tự T0.1 → T1.9. Không làm việc của sprint sau, không thêm tính năng ngoài tài liệu.
2. Mỗi task một commit (hoặc một PR nhỏ), message dạng `T1.3: import memrise json`.
3. Logic nghiệp vụ nằm trong `crates/core` và có unit test; `server` và `cli` chỉ là lớp mỏng gọi vào `core`.
4. Không gọi mạng thật trong test. LLM dùng mock provider; logic chọn từ, parse, validate, map dữ liệu tách thành hàm thuần để test không cần Mongo.
5. Không bao giờ log hoặc commit bí mật hay file trong `dumps/`. Kiểm tra `.gitignore` trước commit đầu tiên.
6. Tài liệu chính thức của Gemini, Groq, Render, Atlas khác mô tả ở đây thì làm theo tài liệu chính thức và ghi chú sự khác biệt trong PR.
7. Hết mỗi sprint: cập nhật `README.md` (chạy local, deploy, biến môi trường, thứ tự chạy CLI) và gửi danh sách việc đã làm, việc còn nợ.

### Ngoài phạm vi (sprint sau)

Nút phát âm và phần luyện tập F1, thuật toán SRS, đưa từ `known` vào hàng ôn tập, mẫu câu F2, chat AI F3, thư viện short video, dashboard.

### Nghiệm thu cuối Sprint 1

- [ ] App chạy trên Render, có mật khẩu, `/health` ổn định.
- [ ] Kho từ có từ Memrise cấp A1 (kèm audio) và khoảng 1000 từ PREP; từ chức năng ở trạng thái `skip`; từ đã học trên Memrise ở trạng thái `known`.
- [ ] Mọi từ `queued` đã được gán CEFR, track, chủ đề.
- [ ] Đặt lộ trình xong, mỗi ngày mở app thấy 10 từ mới cố định trong ngày, đúng cấp độ, đa số có nghĩa tiếng Việt, 2 ví dụ song ngữ và collocation.
- [ ] Sinh được từ theo CEFR, track, chủ đề; từ sinh ra không trùng kho; chủ đề được đặt ưu tiên thì xuất hiện trong lô ngày hôm sau.
- [ ] Kho hết từ khớp lộ trình thì app tự sinh thêm, tối đa một lần mỗi ngày.
- [ ] Gemini hết quota thì app tự chuyển sang Groq.
- [ ] CI xanh, không có bí mật hay file dump trong lịch sử Git.
