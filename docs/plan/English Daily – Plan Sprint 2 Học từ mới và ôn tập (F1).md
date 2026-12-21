# English Daily – Plan Sprint 2: Học từ mới và ôn tập (F1)

*Soạn bởi Claude (vai PO) · 14/12/2026 · Phiên bản 1.1 (đã gộp quyết định sau rà soát của agent, xem mục 9)*

Sprint 2 biến kho từ của Sprint 1 thành trải nghiệm học hằng ngày: xem 10 từ mới dạng thẻ, luyện tập kiểu Memrise có phát âm, rồi ôn từ đến hạn theo lịch lặp lại ngắt quãng (SRS). Agent làm 12 task theo thứ tự, mỗi task một commit, theo quy tắc làm việc ở plan Sprint 0 & 1.

## 0. Phạm vi và điều kiện bắt đầu

**Trong phạm vi:** Feature 1 gồm thẻ giới thiệu, luyện tập từ mới, ôn tập SRS, phát âm, thống kê ngày và streak.

**Ngoài phạm vi:** mẫu câu (F2), chat AI (F3), nói thử bằng micro, short video, thuật toán FSRS, thông báo nhắc học.

**Điều kiện bắt đầu:** Sprint 1 đã nghiệm thu (lô từ hằng ngày chạy đúng với dữ liệu Memrise đã gán nhãn, app chạy trên Render). Bug nào của Sprint 1 còn mở thì sửa trước.

**Kết quả cuối Sprint 2:** mở app, bấm "Học từ mới", xem thẻ 5 từ, nghe phát âm, luyện đến khi thuộc. Hôm sau bấm "Ôn tập" để ôn đúng các từ đến hạn. Trang chủ hiện số từ cần ôn và streak.

## 1. Quyết định sản phẩm

| # | Quyết định | Lý do |
| --- | --- | --- |
| 1 | Dùng thang cấp độ 1–6 với khoảng cách ôn 1, 3, 7, 14, 30, 90 ngày, thay cho SM-2 đã nói ở backlog đầu | Khớp cảm giác Memrise, dễ hiểu, dễ test. SRS là module thuần nên sau này đổi sang FSRS không ảnh hưởng chỗ khác |
| 2 | Logic của phiên học chạy ở trình duyệt, server chỉ ghi kết quả | Render ngủ hoặc chậm giữa chừng không làm đứt phiên; không cần lưu session phía server |
| 3 | Không gọi AI trong Sprint 2 | Mọi bài tập sinh bằng code từ dữ liệu có sẵn, 0 request LLM mỗi phiên |
| 4 | Chỉ từ "đã trồng" (qua đủ 4 bài) mới vào lịch ôn | Thoát giữa chừng thì từ chưa trồng vẫn là từ mới, hôm sau thấy lại |
| 5 | Hạn ôn tính theo đầu ngày (00:00 giờ Việt Nam) | Sáng mở app thấy cả bộ cần ôn, không phụ thuộc hôm qua học lúc mấy giờ |
| 6 | Audio ưu tiên file Memrise, dự phòng giọng trình duyệt; thẻ giới thiệu có thêm nút giọng US và UK | Audio người thật tốt hơn; từ của AI hoặc PREP không có file vẫn nghe được |
| 7 | Thẻ giới thiệu có nút "Tôi đã biết từ này" | Tránh học lại từ quá dễ: `status = known`, không tạo tiến độ |
| 8 | Tối đa 50 từ ôn mỗi ngày (chỉnh được) | Tránh "tuyết lở" sau vài ngày nghỉ; từ quá hạn lâu nhất được ưu tiên |

## 2. Trải nghiệm học

### 2.1 Thẻ giới thiệu

Mỗi thẻ gồm: từ (chữ lớn), IPA, loại từ, nhãn CEFR và chủ đề, nghĩa tiếng Việt (kèm `definition_en` nếu có), 2 ví dụ EN/VI (mỗi câu có nút nghe), collocation.

Nút: ▶ audio Memrise (chỉ hiện khi có `audio_url`), 🇺🇸 và 🇬🇧 (giọng trình duyệt), "Tôi đã biết từ này", "Bỏ qua từ này" (`skip`), "Tiếp". Từ chưa có nghĩa tiếng Việt (mục 9, quy ước 2) vẫn hiện thẻ với dữ liệu đang có, kèm nút "Bổ sung lại" (gọi `/api/words/enrich`), nhưng chưa vào phần luyện tập cho đến khi có nghĩa.

### 2.2 Phiên học từ mới

Lô hôm nay chia thành các nhóm 5 từ (cài đặt `session_chunk`). Mỗi nhóm: xem lần lượt từng thẻ, rồi vào luyện tập. Mỗi từ phải qua 4 bài theo thứ tự:

| Bước | Dạng bài | Cách làm |
| --- | --- | --- |
| 1 | `mc_en_vi` | Xem từ EN (có nút nghe), chọn nghĩa VI trong 4 đáp án |
| 2 | `mc_vi_en` | Xem nghĩa VI, chọn từ EN trong 4 đáp án |
| 3 | `listen_choose` | Nghe, chọn từ EN trong 4 đáp án (không hiện chữ) |
| 4 | `type_vi_en` | Xem nghĩa VI, gõ từ EN |

Hàng đợi trộn các từ trong nhóm; không hỏi cùng một từ hai lần liên tiếp trừ khi chỉ còn một từ.

- **Đúng:** từ sang bước kế tiếp.
- **Sai:** hiện đáp án đúng, phát âm, hiện lại ví dụ; từ lùi 1 bước (tối thiểu bước 1) và quay lại hàng đợi sau 2 từ khác.
- **Qua bước 4:** từ được "trồng", gửi kết quả lên server.
- **Xong nhóm:** màn tóm tắt (số từ, số lần sai, từ sai nhiều nhất), rồi sang nhóm kế hoặc về trang chủ.

Thoát giữa chừng thì từ đã trồng được giữ, từ chưa trồng vẫn là từ mới của hôm nay.

### 2.3 Chấm bài gõ

Chuẩn hóa cả đáp án và đầu vào: chữ thường, trim, gộp khoảng trắng, bỏ dấu câu ở hai đầu. Chấp nhận `word_key` hoặc `lemma`. Nếu sai đúng 1 ký tự và từ dài từ 5 ký tự trở lên thì báo "Gần đúng" và cho thử lại một lần, không tính là sai. Trường hợp khác sai là sai.

### 2.4 Phiên ôn tập

Hàng đợi gồm các từ có `due_at <= bây giờ`, quá hạn lâu nhất đứng trước, tối đa `daily_review_cap` từ. Mỗi từ một bài, chọn theo cấp độ hiện tại:

| Cấp hiện tại | Dạng bài |
| --- | --- |
| 1 | `mc_en_vi` hoặc `mc_vi_en` (ngẫu nhiên) |
| 2 | `listen_choose` |
| 3 | `type_vi_en` |
| 4 | `listen_type` (nghe, gõ lại từ) |
| 5–6 | `type_vi_en` hoặc `listen_type` (ngẫu nhiên) |

Sai thì hiện đáp án và hỏi lại sau 3 từ khác, lặp đến khi đúng. Lần trả lời đầu tiên mới tính cho SRS. Mỗi từ gửi đúng một kết quả lên server khi hoàn tất.

### 2.5 Từ gây nhiễu (distractor)

Server chọn sẵn cho mỗi từ 3 nghĩa VI sai và 3 từ EN sai. Ưu tiên cùng `pos` và cùng hoặc gần CEFR; loại nghĩa trùng với nghĩa đúng (so sánh sau chuẩn hóa); thiếu thì lấy bổ sung từ kho. Vẫn không đủ 3 thì không tạo bài trắc nghiệm cho từ đó, client chuyển sang bài gõ. Không dùng AI.

### 2.6 Âm thanh

- Thứ tự theo cài đặt `audio_source` (mặc định `memrise`): từ có `audio_url` thì phát file; tải lỗi hoặc quá 3 giây thì chuyển sang giọng trình duyệt.
- Giọng trình duyệt dùng `speechSynthesis`, chọn voice theo `accent` (`us` → en-US, `gb` → en-GB), chờ sự kiện `voiceschanged`. Không có voice đúng giọng thì dùng voice `en-*` khác và báo rõ. Không có voice tiếng Anh nào thì hiện banner "Thiết bị không có giọng đọc tiếng Anh" thay vì im lặng, và các bài nghe tự đổi sang bài chữ tương ứng.
- Thẻ `<audio>` đặt `referrerpolicy="no-referrer"`.
- iOS/Safari chỉ phát âm sau thao tác chạm: bài nghe luôn có nút phát; tự phát khi vào bài chỉ sau khi người dùng đã chạm ít nhất một lần trong phiên.

## 3. Data model

### Collection `progress`

```json
{
  "word_id": "ObjectId",
  "level": 1,
  "due_at": "DateTime (UTC, đầu ngày giờ Việt Nam)",
  "reps": 0,
  "lapses": 0,
  "plant_mistakes": 0,
  "planted_at": "DateTime",
  "last_reviewed_at": null,
  "last_result_id": "uuid"
}
```

Index: unique `word_id`; index `due_at`. Một từ có `progress` thì nằm trong lịch ôn, trừ khi `status = skip`.

### Collection `daily_stats`

```json
{ "date": "2026-12-14", "planted": 5, "reviewed": 12, "review_first_try_correct": 9 }
```

Index unique `date`. Cập nhật bằng `$inc` trong các endpoint plant và review. Một ngày "có học" khi `planted + reviewed > 0`.

### Trạng thái từ

`queued` → (trồng) `learning`. "Tôi đã biết" → `known` và xóa `progress` nếu có. "Reset tiến độ" → xóa `progress`, `status = queued`.

### Mở rộng `settings`

```json
{ "accent": "us", "audio_source": "memrise", "daily_review_cap": 50, "session_chunk": 5 }
```

Thiếu trường (document cũ từ Sprint 1) thì dùng giá trị mặc định ở trên; `accent` nhận `us` | `gb`, `audio_source` nhận `memrise` | `tts`, `daily_review_cap` trong 10–200, `session_chunk` trong 3–10.

## 4. SRS

| Cấp | 1 | 2 | 3 | 4 | 5 | 6 |
| --- | --- | --- | --- | --- | --- | --- |
| Khoảng cách tới lần ôn kế (ngày) | 1 | 3 | 7 | 14 | 30 | 90 |

- **Trồng:** `level = 1`, `due_at` = 00:00 ngày mai (giờ Việt Nam).
- **Ôn, đúng ở lần đầu:** `level = min(6, level + 1)`, `due_at` = 00:00 của (hôm nay + khoảng cách của cấp mới); `reps + 1`. Tính từ **hôm nay**, không tính từ hạn cũ, nên từ quá hạn không bị đẩy xa hơn công bằng.
- **Ôn, sai ở lần đầu:** `level = max(1, level - 2)`, `lapses + 1`, `due_at` = 00:00 ngày mai.
- Cùng một `result_id` gửi lại thì trả nguyên trạng thái hiện có, không áp dụng lần hai.

## 5. API Sprint 2

Mọi route yêu cầu Basic Auth như Sprint 1.

| Method | Path | Mô tả |
| --- | --- | --- |
| GET | `/api/learn/today` | `{date, chunk_size, words: [{word, ready, distractors: {meanings_vi, words}, progress}], counts: {total, planted, remaining}}`. Toàn bộ lô hôm nay trừ từ `skip` và `known`; `progress` là null nếu chưa trồng |
| POST | `/api/learn/plant` | `{word_id, result_id, mistakes}` → tạo `progress` (lưu `plant_mistakes`), `status = learning`, cập nhật `daily_stats`. Đã có `progress` thì trả bản hiện có (200), không đếm lại |
| GET | `/api/review/due` | Query `limit` (mặc định `daily_review_cap`). `{items: [{word, distractors, progress}], total_due, cap}` |
| POST | `/api/review/result` | `{word_id, result_id, first_try_correct}` → áp dụng SRS, trả `progress` mới |
| GET | `/api/stats/today` | `{date, planted, reviewed, accuracy, due_now, due_tomorrow, streak}`; `accuracy` là null khi `reviewed = 0` |
| GET | `/api/words` | Như Sprint 1, mỗi item thêm `progress: {level, due_at, reps, lapses} \| null` |
| POST | `/api/words/{id}/known` | `status = known`, xóa `progress` |
| POST | `/api/words/{id}/reset-progress` | Xóa `progress`; nếu `status = learning` thì về `queued`, còn `known` hoặc `skip` giữ nguyên |
| PUT | `/api/settings` | Thêm 4 trường mục 3 |

`streak` = số ngày liên tiếp có học, tính lùi từ hôm nay; nếu hôm nay chưa học thì tính từ hôm qua (streak chưa đứt cho tới hết ngày).

## 6. Task

### T2.1 Data model và index

Thêm model `Progress`, `DailyStats`, mở rộng `Settings` theo mục 3. `ensure_indexes` bổ sung index mới. Đọc `settings` cũ thiếu trường thì dùng mặc định, không lỗi.

**DoD:** Chạy server hai lần liên tiếp không lỗi; unit test đọc document `settings` kiểu Sprint 1 ra giá trị mặc định đúng.

### T2.2 Module SRS (`core::srs`)

Hàm thuần, không đụng DB:

```rust
pub const LADDER_DAYS: [i64; 6] = [1, 3, 7, 14, 30, 90];
pub fn start_of_day_utc(date: NaiveDate, tz: Tz) -> DateTime<Utc>;
pub fn plant(today: NaiveDate, tz: Tz, result_id: &str) -> Progress;
pub fn apply_review(p: &Progress, first_try_correct: bool,
                    today: NaiveDate, tz: Tz, result_id: &str) -> Progress;
```

Quy tắc theo mục 4.

**DoD:** Unit test: mỗi cấp 1→6 đúng lên cấp; cấp 6 đúng giữ nguyên cấp 6, hẹn 90 ngày; sai ở cấp 6 → cấp 4; sai ở cấp 1 và 2 → cấp 1; `due_at` của 2026-12-15 giờ Việt Nam là `2026-12-14T17:00:00Z`; từ quá hạn 5 ngày trả lời đúng thì hạn mới tính từ hôm nay; `result_id` lặp lại không đổi gì.

### T2.3 Từ gây nhiễu (`services::distractors`)

Hàm thuần `build_for(word, candidates) -> Option<Distractors>` theo mục 2.5, và hàm lấy ứng viên từ Mongo (tối đa 300 từ cùng `pos`, `cefr` trong khoảng ±1 của từ đích, `status` khác `skip`; thiếu thì lấy thêm từ bất kỳ). Gọi một lần cho cả lô để tránh truy vấn lặp.

**DoD:** Unit test: không trùng nghĩa đúng, không chứa chính từ đó hoặc cùng `lemma`, không có hai đáp án giống nhau, ưu tiên cùng `pos`, thiếu ứng viên trả `None`.

### T2.4 Endpoint học từ mới

`GET /api/learn/today` và `POST /api/learn/plant` theo mục 5. Tái dùng `get_or_create_today_batch` của T1.7. `plant` kiểm tra từ tồn tại và `status` là `queued` hoặc `learning`.

**DoD:** Test tích hợp bằng router Axum và store giả như các endpoint Sprint 1: lô trả đúng từ, từ `skip`/`known` bị loại; `plant` lần hai với cùng `result_id` vẫn 200 và không tăng `daily_stats.planted`.

### T2.5 Endpoint ôn tập

`GET /api/review/due` (sắp theo `due_at` tăng dần, cắt theo `limit`, trả cả `total_due`) và `POST /api/review/result` (gọi `srs::apply_review`, cập nhật `daily_stats`, idempotent theo `result_id`). Bỏ qua các từ `status = skip`.

**DoD:** Test tích hợp: từ chưa đến hạn không xuất hiện; `limit` được tôn trọng; gửi kết quả hai lần với cùng `result_id` chỉ tính một lần.

### T2.6 Thống kê và streak

`GET /api/stats/today` theo mục 5. Viết hàm thuần `compute_streak(study_dates, today) -> u32`.

**DoD:** Unit test: hôm nay chưa học nhưng hôm qua có thì streak không về 0; thiếu một ngày giữa chừng thì chuỗi đứt; không có ngày nào thì 0; `due_tomorrow` chỉ đếm từ có hạn trong ngày mai.

### T2.7 Cài đặt và thao tác từ

Mở rộng `PUT /api/settings` với 4 trường mới và kiểm tra giá trị. Thêm `POST /api/words/:id/known` và `POST /api/words/:id/reset-progress`.

**DoD:** Test: giá trị ngoài khoảng bị `400`; `known` xóa `progress`; `reset-progress` đưa `status` về `queued`.

### T2.8 Frontend: `web/audio.js`

Module ES, giao diện:

```js
export function initAudio({ accent, source })
export function playWord({ word, audioUrl, accent })      // trả Promise<'memrise'|'tts'|'none'>
export function speakSentence(text, accent)
export function ttsAvailable()                              // có voice en-* hay không
```

Thực hiện đầy đủ mục 2.6. Hàm trả `'none'` khi không phát được để UI hiện thông báo.

**DoD:** Kiểm thử tay trên Chrome desktop, Chrome Android, Safari iOS: nút nghe hoạt động; audio Memrise lỗi thì tự chuyển sang giọng trình duyệt; thiết bị không có voice thì thấy banner chứ không im lặng.

### T2.9 Frontend: engine phiên học (`web/engine.js`)

Module ES thuần, không chạm DOM, có test chạy bằng `node --test` (không cần cài thư viện). Giao diện gợi ý:

```js
export function normalizeAnswer(s)
export function isAlmost(input, target)            // lệch đúng 1 ký tự, độ dài >= 5
export function reviewKindForLevel(level, rnd)    // theo bảng mục 2.4
export function createLearnSession(words, opts)   // hàng đợi 4 bước mỗi từ
export function createReviewSession(items, opts)  // một bài mỗi từ, sai thì hỏi lại
export function nextExercise(session)             // {wordId, kind, options?}
export function submitAnswer(session, answer)     // {correct, almost, correctAnswer, event?}
export class Outbox { enqueue(ev); flush(fetchFn) } // lưu localStorage, thử lại có backoff
```

`event` là `plant` hoặc `review_result` kèm `result_id` (uuid do client sinh). `Outbox` giữ sự kiện chưa gửi được qua lần tải lại trang, gửi lại theo thứ tự, bỏ trùng theo `result_id`. Thêm bước `node --test web/` vào CI.

**DoD (test engine):** không hỏi cùng một từ hai lần liên tiếp; sai thì lùi một bước và quay lại sau 2 từ; qua đủ 4 bước phát đúng một sự kiện `plant` với số lỗi đúng; bài trắc nghiệm không có distractor thì tự chuyển sang bài gõ; bài nghe khi `ttsAvailable()` sai và không có audio thì đổi sang bài chữ; ôn tập sai thì hỏi lại sau 3 từ và `first_try_correct = false`; `Outbox` giữ lại sự kiện khi gửi lỗi và không gửi trùng.

### T2.10 Giao diện học từ mới (`learn.html`)

Thẻ giới thiệu (2.1) rồi luyện tập (2.2), dùng `engine.js` và `audio.js`. Thanh tiến độ nhóm; nút đáp án cao tối thiểu 48px; phím tắt 1–4 chọn đáp án và Enter gửi bài gõ trên máy tính. Phản hồi đúng/sai có cả chữ và biểu tượng, không chỉ dựa vào màu. Mọi sự kiện gửi qua `Outbox`. Có màn tóm tắt cuối nhóm và nút Thoát.

**DoD:** Học trọn một nhóm 5 từ trên điện thoại: xem thẻ, nghe được, sai một bài gõ thì thấy đáp án và từ quay lại, cuối nhóm có tóm tắt; `progress` của 5 từ xuất hiện trong Atlas; tải lại trang giữa chừng không mất kết quả đã gửi.

### T2.11 Ôn tập, trang chủ, Kho từ

- `review.html`: phiên ôn theo mục 2.4, màn tóm tắt cuối phiên.
- `index.html`: thêm thẻ thống kê (streak, đã học hôm nay, số từ đến hạn) và hai nút lớn "Học từ mới" và "Ôn tập" (ẩn nút Ôn tập khi không có từ đến hạn). Danh sách thẻ từ của lô hôm nay chuyển xuống dưới, mặc định thu gọn.
- `words.html`: thêm cột Cấp và Hạn ôn; nút "Reset tiến độ".
- `settings.html`: thêm 4 cài đặt mới.

**DoD:** Hôm sau, các từ đã trồng hiện đúng trong Ôn tập; trả lời đúng thì cấp tăng và hạn lùi đúng bảng; trả lời sai thì cấp giảm và hạn về ngày mai; Kho từ hiển thị cấp và hạn đúng.

### T2.12 (Tùy chọn) Nạp tiến độ từ Memrise

Chỉ làm sau khi T2.1–T2.11 đã nghiệm thu. Subcommand `cli seed-memrise-progress`: với từ có `memrise.learned = true` và chưa có `progress`, tạo `progress` với `level = 1 + round(growth_level * 5 / 9)` (giới hạn 1–6). Hạn: `last_answered_at` + khoảng cách của cấp; nếu đã quá hạn thì rải đều ngẫu nhiên theo `word_key` trong 14 ngày tới để không bị dồn một ngày. `status` giữ nguyên `known`. Có `--dry-run` in số từ theo từng cấp và phân bố hạn.

**DoD:** Dry-run xong, chạy thật; chạy lần hai không tạo thêm bản ghi; trang Ôn tập không có ngày nào vượt `daily_review_cap` sau khi nạp.

## 7. Nghiệm thu cuối Sprint 2

- [ ] `cargo test --workspace` và `node --test web/` xanh; CI xanh.
- [ ] Học trọn 5 từ trên điện thoại, nút nghe hoạt động ở mọi bài (audio Memrise hoặc giọng trình duyệt); thiết bị không có giọng thì thấy banner rõ ràng.
- [ ] Sai bài gõ: thấy đáp án, từ quay lại, lùi một bước. Gõ sai đúng 1 ký tự ở từ dài thì được thử lại.
- [ ] Thoát giữa chừng rồi mở lại: từ chưa trồng vẫn là từ mới, từ đã trồng không mất.
- [ ] Hôm sau Ôn tập hiện đúng các từ đã trồng; đúng thì lên cấp, sai thì về hạn mai.
- [ ] "Tôi đã biết từ này" làm từ biến khỏi lô và không vào ôn tập.
- [ ] Streak và thống kê đúng sau hai ngày học liên tiếp.
- [ ] Log server không có request LLM nào trong một phiên học hoặc ôn.
- [ ] Render ngủ rồi mở lại giữa phiên: phiên tiếp tục được, kết quả gửi lại thành công khi server tỉnh.

## 8. Quy tắc và bước tiếp theo

Quy tắc làm việc của agent giữ nguyên như plan Sprint 0 & 1, thêm hai điều: logic nghiệp vụ mới (SRS, distractor, streak) phải là hàm thuần có test trước khi nối vào HTTP; frontend không thêm thư viện ngoài, test chạy bằng `node --test`.

Sprint 3 (Feature 2, mẫu câu) sẽ dùng các từ đã trồng trong `progress` và trường `fit_patterns` của từ để ghép bài. Quyết định đã chốt từ Sprint 1: `fit_patterns` hiểu theo nghĩa rộng, là các mẫu mà từ dùng được trong một câu tự nhiên.

## 9. Quy ước bổ sung (v1.1, sau rà soát của agent)

Các mục dưới đây là quyết định chính thức của PO; khi mâu thuẫn với phần trên thì mục này thắng. Mỗi quy ước đều cần có test đi kèm.

1. **`GET /api/words` trả thêm `progress`** (T2.11). `WordDto` có `progress: {level, due_at, reps, lapses} | null`, lấy bằng một truy vấn `$in` trên `progress` cho các `word_id` của trang hiện tại, không truy vấn từng từ.
2. **Từ chưa có nghĩa tiếng Việt chưa "sẵn sàng"** (T2.4, T2.10). `meaning_display` = `meaning_vi` nếu không rỗng, ngược lại `meaning_vi_ai`, ngược lại không có. Từ không có nghĩa thì `ready = false`: hiện thẻ giới thiệu và nút "Bổ sung lại", nhưng không vào hàng luyện tập, và `POST /api/learn/plant` từ chối với `400 not_ready`. `definition_en` chỉ hiển thị trên thẻ, không dùng làm đề bài. Nhóm học gồm các từ `ready` và `progress = null`; thiếu thì lấy tiếp từ `ready` kế trong lô. Đầu phiên hiện dòng "N từ chưa có nghĩa tiếng Việt" nếu có.
3. **Lọc ứng viên distractor** (T2.3). Chỉ nhận ứng viên có `meaning_display` không rỗng và `status` khác `skip`. Từ đích có `pos` null thì bỏ tiêu chí `pos`, chỉ ưu tiên `cefr` ±1.
4. **Danh sách của `/api/learn/today`** (T2.4). Trả đủ lô (trừ `skip` và `known`) kèm `progress`. UI tính tiến độ `planted / total` từ đó và chỉ chia nhóm học từ các từ `ready` có `progress = null`.
5. **Hàng đợi ôn** (T2.5). Lọc `status = skip` ngay trong truy vấn, trước khi sắp xếp và cắt `limit`, để không bị hụt số lượng. Không lọc theo `status = learning`: từ `known` mà có `progress` (từ T2.12) vẫn vào ôn; `total_due` đếm cùng điều kiện. `reset-progress` xóa `progress`, và chỉ đưa `status` về `queued` khi đang là `learning`.
6. **Chấm bài gõ** (T2.9). "Gần đúng" là khoảng cách Levenshtein bằng đúng 1 (thêm, bớt hoặc thay một ký tự), từ đích dài từ 5 ký tự. Mỗi câu hỏi chỉ được thử lại một lần; thử lại mà vẫn sai (kể cả vẫn lệch một ký tự) thì tính là sai và hiện đáp án.
7. **ES module và CI** (T2.9). Thêm `web/package.json` chỉ gồm `{"type": "module"}` để `node --test web/` chạy được file `.js`. CI dùng `actions/setup-node@v4` với Node 22.
8. **`accuracy`** (T2.6) = `review_first_try_correct / reviewed`, và là `null` khi `reviewed = 0`; giao diện hiện "—" thay vì 0%.
9. **Idempotency và thống kê** (T2.4, T2.5). Chỉ tăng `daily_stats` khi thao tác thật sự thay đổi dữ liệu. Với `plant`: chèn `progress` có unique index trên `word_id`, trùng khóa thì không tăng thống kê. Với `review/result`: dùng `find_one_and_update` có điều kiện `last_result_id != result_id`, chỉ khi khớp mới `$inc`. Test: gửi cùng một sự kiện hai lần thì thống kê chỉ tăng một lần.
10. **Trường `mistakes`** (T2.4). Lưu vào `progress.plant_mistakes` (số nguyên, mặc định 0). Sprint 2 chưa hiển thị; dùng cho màn hình "từ khó" về sau.
11. **Cú pháp route Axum 0.8**: dùng `/api/words/{id}/known` và `/api/words/{id}/reset-progress`.
12. **Ý nghĩa của `known`.** Bấm "Tôi đã biết" thì xóa `progress` (không ôn). Nạp Memrise ở T2.12 thì giữ `known` và có `progress` (có ôn). Cả hai hợp lệ; trang Kho từ hiển thị cấp và hạn cho mọi từ có `progress`, kể cả từ `known`.
