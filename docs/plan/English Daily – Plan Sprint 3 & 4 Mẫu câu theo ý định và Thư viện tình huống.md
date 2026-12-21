# English Daily – Plan Sprint 3 & 4: Mẫu câu theo ý định và Thư viện tình huống

*Soạn bởi Claude (vai PO) · 14/12/2026 · Phiên bản 1.0*

Sprint 3 làm Feature 2 (luyện mẫu câu) nhưng tổ chức quanh **ý định giao tiếp** thay vì danh sách cấu trúc rời rạc; Sprint 4 xây Thư viện tình huống để gắn mọi thứ lại theo khung 8 lớp của chủ dự án. Sprint 3 được đặc tả đủ để giao cho agent. Sprint 4 mới ở mức thiết kế, sẽ được chi tiết hóa sau khi Sprint 3 chạy thật.

## 0. Phạm vi và điều kiện bắt đầu

**Sprint 3 gồm:** thư viện ý định (7 ý định cấp 1), 12 mẫu câu gắn ý định, ngân hàng câu do AI sinh và cache, 5 dạng bài, chấm bằng AI có trần quota, SRS cho mẫu câu, sổ lỗi (`mistakes`), giao diện luyện mẫu câu và trang thư viện ý định.

**Sprint 3 không gồm:** tình huống, chunk, từ nối, cách nói tự nhiên (Sprint 4); chat AI với nhân vật phim (F3); nói bằng micro.

**Điều kiện bắt đầu:** Sprint 2 đã qua UAT, DB thật đã có từ đã trồng (`progress`). F2 ghép mẫu câu với từ bạn đã học, nên chưa có từ đã trồng thì F2 không có gì để luyện.

**Kết quả cuối Sprint 3:** mở app thấy thẻ “Luyện mẫu câu”. Mỗi ngày học tối đa một mẫu mới, kèm ôn các mẫu đến hạn và làm lại những câu từng sai, toàn bộ dùng các từ bạn đã học ở F1.

## 1. Khung 8 lớp trong memup

| Lớp | Nơi sống trong memup | Sprint |
| --- | --- | --- |
| 1. Situation | Collection `situations`, trang Tình huống | 4 |
| 2. Intention | Collection `intents`; mỗi mẫu câu thuộc một ý định | **3** |
| 3. Semantic Frame | Không phải thư viện riêng: là “khung chỗ trống” của một ý định trong một tình huống (gọi đồ uống: món gì, cỡ nào, mang đi hay uống tại chỗ) | 4 |
| 4. Sentence Pattern | Collection `patterns` (12 mẫu cấp 1) và bài tập F2 | **3** |
| 5. Vocabulary & Chunk | Collection `words` với `kind = word` (Sprint 1–2) và `kind = chunk` (Sprint 4), học bằng engine F1 | 1–2, 4 |
| 6. Connection | `words.kind = connector` (and, because, but, so, then…) | 4 |
| 7. Natural Expression | `words.kind = natural_expression` | 4 |
| 8. Real Conversation | Hội thoại kịch bản không cần AI (Sprint 4), rồi F3 chat tình huống × nhân vật phim | 4–5 |

Người học không thấy 8 thư viện như 8 menu. Chúng là cấu trúc nội dung bên dưới; người học chỉ thấy một luồng: chọn tình huống, học những ý định cần dùng, luyện, rồi nói.

## 2. Quyết định sản phẩm Sprint 3

| # | Quyết định | Lý do |
| --- | --- | --- |
| 1 | Mẫu câu gom theo ý định; ý định là đơn vị học mới, 7 ý định cấp 1 | Học “khi nào dùng” trước “dùng cấu trúc nào”, đúng tinh thần khung 8 lớp |
| 2 | Mỗi ngày mở tối đa 1 mẫu mới, và chỉ khi có ít nhất 3 từ đã trồng phù hợp mẫu đó | Không học mẫu mà chưa có từ để dùng |
| 3 | Mẫu câu có SRS riêng, dùng lại thang 1–6 của F1 | Nhất quán, tái dùng code |
| 4 | Ngày học của F2 cũng tính vào streak | Một thói quen học, không tách thành hai streak |
| 5 | Ngân hàng câu do AI sinh một lần rồi cache. Bài chọn, điền, sắp xếp tự chấm bằng code, không tốn AI | Tiết kiệm quota free tier |
| 6 | Chỉ bài dịch và bài tự đặt câu mới gọi AI chấm, trần 60 lần mỗi ngày. Vượt trần hoặc AI lỗi thì người học tự đối chiếu đáp án mẫu | Không bao giờ kẹt phiên học |
| 7 | Câu dịch/đặt câu sai (do AI chấm) không hỏi lại ngay trong phiên; lưu vào `mistakes`, phiên sau hỏi lại bằng câu khác | Hỏi lại đúng đề sau khi đã thấy đáp án không đo được việc nhớ |
| 8 | Câu do AI sinh phải qua kiểm tra bằng code (chữ ký mẫu, từ mục tiêu, độ dài) trước khi lưu | AI hay viết sai mẫu hoặc thiếu từ mục tiêu |
| 9 | Dự phòng khi không có câu AI: dùng `words.examples` và ví dụ seed của mẫu | F2 vẫn chạy được khi AI hết quota |

## 3. Ý định và mẫu câu

### 3.1 Bảy ý định cấp 1

| Thứ tự | `code` | Tên | Khi nào dùng | Mẫu |
| --- | --- | --- | --- | --- |
| 1 | `state_need` | Nêu nhu cầu | Khi cần hoặc muốn có thứ gì, làm việc gì | 1@1, 2@1 |
| 2 | `ask_help` | Nhờ giúp đỡ | Khi nhờ người khác làm gì cho mình | 3@1 |
| 3 | `ask_permission` | Xin phép | Khi muốn làm gì đó và cần người khác đồng ý | 4@1 |
| 4 | `offer_help` | Đề nghị giúp | Khi muốn giúp người khác | 8@1 |
| 5 | `share_plans` | Nói dự định và kế hoạch | Khi nói về điều sắp làm | 5@1, 6@1 |
| 6 | `state_obligation` | Nêu việc phải làm | Khi nói mình cần/phải làm việc gì | 7@1 |
| 7 | `recount_past` | Kể chuyện đã qua | Khi kể về chuyến thăm, việc mua sắm, nơi đã đến, việc đã không làm | 9@1, 10@1, 11@1, 12@1 |

Thứ tự cột đầu là thứ tự mở mẫu mới (trong cùng ý định thì theo mã mẫu). Thứ tự này có thể đổi sau khi chuẩn hóa theo tình huống ở Sprint 4.

### 3.2 Thuộc tính mới của `patterns`

Mỗi mẫu thêm `intent`, `register` (`neutral` | `polite` | `casual`), `signature` (biểu thức chính quy không phân biệt hoa thường, dùng để kiểm tra câu AI sinh) và `note_vi` (một câu ghi chú cách dùng; agent soạn nháp, PO duyệt trong PR). `register` bằng `polite` cho 2@1 và 3@1, còn lại `neutral`. Chữ ký:

```
1@1   \bneeds?\b
2@1   \b(i'd|i would|we'd|we would) like\b
3@1   \bcould you\b
4@1   \b(can|may|could) i\b
5@1   \bgoing to\b
6@1   \b(i'm|i am|we're|we are|he's|she's|they're)\s+\w+ing\b
7@1   \b(have|has) to\b
8@1   \b(let me|shall i)\b
9@1   \bvisited\b
10@1  \bbought\b
11@1  \bwent to\b
12@1  \b(didn't|did not)\b
```

Trước khi so khớp, chuẩn hóa dấu nháy cong `’` thành `'`.

## 4. Trải nghiệm F2

### 4.1 Thẻ mẫu mới

Khi mở một mẫu mới, hiện thẻ theo thứ tự: **ý định trước** (“Khi bạn cần hoặc muốn…”), rồi cấu trúc, `note_vi`, 2 ví dụ EN/VI có nút nghe (giọng trình duyệt, dùng lại `audio.js`), và nếu ý định có mẫu anh em thì nêu khác biệt (ví dụ 2@1 lịch sự hơn 1@1). Cuối thẻ liệt kê các từ đã trồng sẽ dùng với mẫu này.

### 4.2 Năm dạng bài

| `kind` | Nội dung | Chấm bằng |
| --- | --- | --- |
| `pick_intent` | Đọc một tình huống ngắn bằng tiếng Việt (`context_vi`), chọn câu tiếng Anh phù hợp trong 4 câu thuộc 4 ý định khác nhau | Code |
| `fill_blank` | Câu có đục chỗ trống cho từ mục tiêu (kèm bản dịch VI), gõ từ còn thiếu | Code |
| `reorder` | Sắp xếp các mảnh từ thành câu hoàn chỉnh (kèm bản dịch VI) | Code |
| `translate` | Dịch câu VI sang EN theo mẫu, dùng từ mục tiêu | Đối chiếu đáp án mẫu, không khớp thì AI |
| `compose` | Tự đặt câu theo mẫu với từ mục tiêu | AI |

`fill_blank` chấp nhận `target_form` (dạng từ thực tế trong câu, ví dụ “bought” cho từ “buy”); dùng lại luật “Gần đúng” của F1. `reorder` chấm bằng so sánh chuỗi sau chuẩn hóa (chữ thường, bỏ dấu câu cuối, gộp khoảng trắng, dấu nháy chuẩn).

### 4.3 Cấp của mẫu và dạng bài

Mẫu được “trồng” khi qua 3 bài đầu của phiên mở mẫu (`pick_intent`, `fill_blank`, `reorder`, mỗi bài dùng một từ khác nhau), thành cấp 1 và hẹn ôn ngày mai. Về sau bài ôn khó dần theo cấp:

| Cấp mẫu | Dạng bài ôn |
| --- | --- |
| 1 | `pick_intent` |
| 2 | `fill_blank` |
| 3 | `reorder` |
| 4 | `translate` |
| 5–6 | `compose` (hoặc `translate`, ngẫu nhiên) |

Mỗi mẫu đến hạn được hỏi 2 bài cùng dạng với hai từ khác nhau; kết quả SRS của mẫu là đúng khi **cả hai** bài đều đúng ở lần đầu. SRS dùng cùng quy tắc và cùng thang 1, 3, 7, 14, 30, 90 ngày như F1.

### 4.4 Chấm bằng AI và khi sai

1. Trước khi gọi AI: câu rỗng hoặc dưới 2 từ thì từ chối ngay; với `translate`, nếu câu khớp đáp án mẫu sau chuẩn hóa thì đúng luôn, không tốn AI.
2. AI trả JSON (mục 7.2). Câu đúng khi AI kết luận `correct`, và code kiểm tra thêm: `uses_pattern` và `uses_target_word` đều true (với `translate` chỉ cần `correct`).
3. Sai: hiện câu đã sửa, giải thích tiếng Việt ngắn và nhãn lỗi; ghi vào `mistakes`; **bài đó không được hỏi lại trong phiên**. Phiên sau, cặp (mẫu, từ) đó được hỏi lại bằng câu khác cho tới khi đúng ở lần đầu thì đánh dấu đã giải quyết.
4. Hết trần 60 lần/ngày hoặc AI lỗi: hiện đáp án mẫu và hai nút “Mình đúng” / “Mình sai” để tự đối chiếu; kết quả được ghi với cờ `self_graded = true`. Hiện dòng nhắc “AI đang bận, tự đối chiếu nhé”.

Bài `compose` không có đáp án mẫu, nên khi AI không khả dụng thì hiện 2 ví dụ của mẫu để người học tự so.

### 4.5 Thành phần một phiên

Mỗi phiên gồm khoảng `pattern_session_size` bài (mặc định 10), xếp theo thứ tự ưu tiên:

1. **Mẫu mới hôm nay** (nếu có): thẻ mẫu + 3 bài trồng.
2. **Lỗi cần làm lại**: tối đa 3 cặp (mẫu, từ) cũ nhất trong `mistakes` chưa giải quyết.
3. **Mẫu đến hạn**: tối đa 3 mẫu, quá hạn lâu nhất trước, mỗi mẫu 2 bài.
4. Nếu còn thiếu: bài bổ sung từ các mẫu đã trồng, ưu tiên cấp thấp.

Mẫu mới chỉ được mở khi thỏa quyết định 2 phần 2, theo thứ tự ý định ở mục 3.1, bỏ qua mẫu chưa đủ từ phù hợp và thử mẫu kế. Từ dùng trong bài lấy từ những từ đã trồng có `fit_patterns` chứa mã mẫu (nghiên theo nghiệm rộng đã chốt ở Sprint 1), ưu tiên từ trồng gần đây nhất và xoay vòng để không lặp từ trong cùng phiên. Không có từ phù hợp thì dùng ví dụ seed của mẫu.

## 5. Data model

### `intents` (mới)

```json
{ "code": "state_need", "name_vi": "Nêu nhu cầu",
  "goal_vi": "Khi bạn cần hoặc muốn có thứ gì, làm việc gì",
  "order": 1, "level": 1, "patterns": ["1@1", "2@1"] }
```

Index unique `code`. Seed 7 ý định ở mục 3.1 (`cli seed-patterns` seed cả ý định và mẫu, chạy lại không tạo trùng).

### `patterns` (mở rộng)

Thêm `intent`, `register`, `signature`, `note_vi` như mục 3.2. Giữ nguyên các trường cũ.

### `sentences` (mới, ngân hàng câu)

```json
{
  "pattern_code": "10@1", "intent": "recount_past", "register": "neutral",
  "en": "I bought a jacket yesterday.", "en_key": "i bought a jacket yesterday",
  "vi": "Hôm qua tôi đã mua một chiếc áo khoác.",
  "context_vi": "Bạn kể cho bạn mình nghe về thứ bạn đã mua hôm qua.",
  "target_word_id": "ObjectId hoặc null", "target_form": "jacket",
  "cefr": "A2", "source": "ai", "created_at": "DateTime"
}
```

`source` là `ai` hoặc `seed` (ví dụ của mẫu, `target_word_id = null`). `en_key` là câu đã chuẩn hóa (chữ thường, bỏ dấu câu cuối, dấu nháy chuẩn, gộp khoảng trắng). Index unique `en_key`; index `(pattern_code, target_word_id)`; index `intent`. Câu từ `words.examples` dùng khi dự phòng được tính lúc chạy, không lưu vào đây.

### `pattern_progress` (mới)

```json
{ "pattern_code": "2@1", "level": 1, "due_at": "DateTime (UTC, đầu ngày giờ Việt Nam)",
  "reps": 0, "lapses": 0, "planted_at": "DateTime",
  "last_reviewed_at": null, "last_result_id": "uuid" }
```

Index unique `pattern_code`; index `due_at`. Trạng thái SRS dùng chung với `progress` của F1 (xem T3.2).

### `mistakes` (mới)

```json
{ "pattern_code": "12@1", "intent": "recount_past", "word_id": "ObjectId",
  "exercise_kind": "compose", "user_text": "I didn't brought my umbrella.",
  "corrected": "I didn't bring my umbrella.",
  "explain_vi": "Sau didn't động từ ở dạng nguyên mẫu: bring.",
  "error_tags": ["tense"], "self_graded": false,
  "created_at": "DateTime", "resolved_at": null }
```

`error_tags` lấy trong tập cố định: `tense`, `word_order`, `preposition`, `article`, `agreement`, `vocabulary`, `spelling`, `other`. Index `(resolved_at, created_at)` và `(pattern_code, word_id)`.

### Mở rộng `daily_stats` và `settings`

`daily_stats` thêm `pattern_planted`, `pattern_reviewed`, `pattern_first_try_correct`, `ai_gradings` (số lần gọi AI chấm trong ngày). Một ngày tính là “có học” khi tổng `planted + reviewed + pattern_planted + pattern_reviewed` lớn hơn 0; `compute_streak` cập nhật theo.

`settings` thêm: `new_patterns_per_day` (mặc định 1, khoảng 0–3), `pattern_session_size` (10, khoảng 5–20), `ai_grading_daily_cap` (60, khoảng 0–300), `min_words_per_new_pattern` (3, khoảng 1–10).

## 6. API Sprint 3

Mọi route yêu cầu Basic Auth, cú pháp route Axum 0.8 (`{id}`).

| Method | Path | Mô tả |
| --- | --- | --- |
| GET | `/api/intents` | `{intents: [{code, name_vi, goal_vi, patterns: [{code, name_vi, progress, available_words}]}]}`; `available_words` là số từ đã trồng có `fit_patterns` chứa mã mẫu |
| GET | `/api/patterns` | Như Sprint 1, mỗi mẫu thêm `intent`, `register`, `note_vi`, `progress`, `available_words` |
| GET | `/api/patterns/session` | `{date, new_pattern, items, counts}` theo mục 4.5. `new_pattern` là null hoặc `{pattern, intro_words}`. Mỗi lần gọi tạo phiên mới từ trạng thái hiện tại (câu đã cache nên gọi lại không tốn AI) |
| POST | `/api/patterns/grade` | Chấm `translate` và `compose`, xem bên dưới |
| POST | `/api/patterns/plant` | `{pattern_code, result_id, mistakes}` → tạo `pattern_progress` cấp 1; trùng thì trả bản hiện có, không đếm lại |
| POST | `/api/patterns/result` | `{pattern_code, result_id, first_try_correct, resolves_mistake_ids?}` → áp SRS, đánh dấu các `mistakes` đã giải quyết; idempotent theo `result_id` |
| POST | `/api/mistakes` | Ghi lỗi tự chấm: `{pattern_code, word_id, exercise_kind, user_text, self_graded: true}` |
| GET | `/api/mistakes` | Query `resolved` (mặc định false), `pattern_code`, `limit` |
| PUT | `/api/settings` | Thêm 4 trường mục 5 |
| GET | `/api/stats/today` | Thêm `pattern_planted`, `pattern_reviewed`, `patterns_due`, `ai_gradings_left` |

### Hình dạng một bài (`items[i]`)

```json
{
  "id": "uuid", "kind": "fill_blank", "pattern_code": "2@1", "intent": "state_need",
  "word_id": "ObjectId hoặc null", "audio_text": "I'd like a black coffee.",
  "pick_intent": { "context_vi": "...", "options": [{"id": "a", "en": "..."}], "answer_id": "a" },
  "fill_blank":  { "en_with_blank": "I'd ___ a black coffee.", "vi": "...", "answer": "like" },
  "reorder":     { "vi": "...", "tokens": ["a", "coffee", "like", "black", "I'd"], "answer": "I'd like a black coffee." },
  "translate":   { "vi": "...", "reference_en": "...", "target_word": "coffee" },
  "compose":     { "structure": "I'd like + N / to V", "target_word": "coffee", "hint_vi": "..." }
}
```

Chỉ khóa tương ứng với `kind` có mặt. Đáp án của bài tự chấm nằm trong payload (app cá nhân, không cần giấu). Trong `pick_intent`, 4 câu thuộc 4 ý định khác nhau.

### `POST /api/patterns/grade`

Body: `{kind, pattern_code, word_id, user_text, vi?, reference_en?}`. Trả:

```json
{ "source": "exact | ai | unavailable", "correct": true,
  "uses_pattern": true, "uses_target_word": true,
  "corrected": "...", "explain_vi": "...", "error_tags": [],
  "mistake_id": null, "reference": null, "ai_gradings_left": 41 }
```

`source = exact` khi khớp đáp án mẫu (không tốn AI). `unavailable` khi hết trần hoặc mọi provider lỗi: `correct` là null và `reference` chứa đáp án hoặc ví dụ mẫu để người học tự đối chiếu. Chấm sai thì server tạo `mistakes` và trả `mistake_id`. Lỗi: `400` nếu câu rỗng hoặc dưới 2 từ, `404` nếu mẫu không tồn tại.

## 7. Prompt LLM

Dùng chung system prompt của plan Sprint 0 & 1 (JSON thuần, tiếng Anh Mỹ, chỉ dùng giá trị trong danh sách cho phép).

### 7.1 Sinh ngân hàng câu

```
Write natural example sentences for an English learner at level {{cefr}}.
For each (word, pattern) pair below, write 2 different sentences. Each sentence must:
- follow the pattern's structure,
- contain the target word in the exact surface form you report in target_form,
- be ONE short everyday sentence, at most {{max_words}} words,
- sound like something a real person would say (not a textbook sentence).
Also return for each sentence:
- vi: natural Vietnamese translation
- context_vi: ONE Vietnamese sentence describing the situation that makes a speaker say it,
  without containing or translating the English sentence

Patterns:
{{patterns_list}}     // mỗi dòng: "2@1 (intent: state_need, register: polite): I'd like + N / to V"

Pairs (word | pos | meaning_vi | pattern_code):
{{pairs_list}}

JSON shape: {"items": [{"word": "", "pattern_code": "",
  "sentences": [{"en": "", "vi": "", "context_vi": "", "target_form": ""}]}]}
```

`{{max_words}}` theo CEFR của từ: A1 là 8, A2 là 10, B1 là 12, B2 là 15. Một lần gọi tối đa 10 từ.

### 7.2 Chấm câu

```
You are a kind English teacher for a Vietnamese learner. Return ONLY valid JSON.
Task type: {{kind}}          // translate | compose
{{task_description}}          // translate: Vietnamese sentence to translate; compose: write one sentence
Target pattern: {{pattern_code}} {{structure}}
Target word: {{target_word}}
Learner's answer: "{{user_text}}"

Rules:
- correct = true only if the sentence is grammatical, natural enough to say,
  uses the target word, follows the target pattern and (for translate) keeps the meaning.
- Ignore capitalization and final punctuation.
- If correct, corrected must equal the learner's sentence.
- explain_vi: 1-2 short Vietnamese sentences about the MAIN error only. Empty if correct.
- error_tags: zero or more of tense, word_order, preposition, article, agreement, vocabulary, spelling, other.

JSON shape: {"correct": bool, "uses_pattern": bool, "uses_target_word": bool,
  "corrected": "", "explain_vi": "", "error_tags": []}
```

Code kiểm tra thêm sau khi nhận kết quả: `error_tags` ngoài tập cho phép bị bỏ; `corrected` rỗng khi `correct = false` thì coi như phản hồi hỏng và thử provider khác.

## 8. Task Sprint 3

Quy tắc làm việc như plan Sprint 0 & 1: mỗi task một commit, logic mới là hàm thuần có test trước khi nối vào HTTP, không thêm thư viện frontend. Rust được thêm crate `regex` (khớp thời gian tuyến tính, không lo bùng nổ backtracking).

### T3.1 Data model, index và seed

Thêm model `Intent`, `Sentence`, `PatternProgress`, `Mistake`; mở rộng `Pattern`, `DailyStats`, `Settings` theo mục 5. `ensure_indexes` bổ sung index mới. `cli seed-patterns` upsert 7 ý định và 12 mẫu (thêm `intent`, `register`, `signature`, `note_vi`; trường cũ giữ nguyên, trường mới ghi bằng `$set`). Agent soạn nháp `note_vi` cho 12 mẫu, PO duyệt trong PR. Ví dụ seed của mỗi mẫu cũng được ghi vào `sentences` với `source = seed`.

**DoD:** Chạy seed hai lần vẫn đúng 7 ý định và 12 mẫu. Test đơn vị: mỗi `intent` của mẫu tồn tại trong `intents` và được liệt kê trong `intents.patterns`; mỗi `signature` biên dịch được và khớp **cả hai** ví dụ seed của mẫu đó.

### T3.2 SRS dùng chung

Tách trạng thái lịch lặp thành `SrsState { level, due_at, reps, lapses, last_result_id }` để `Progress` (F1) và `PatternProgress` cùng dùng `srs::plant` và `srs::apply_review`. Hành vi của F1 không đổi.

**DoD:** Toàn bộ test SRS của Sprint 2 vẫn xanh, không sửa; thêm test chạy cùng các kịch bản trên `PatternProgress`.

### T3.3 Kiểm tra câu (`core::services::sentence_check`)

Hàm thuần:

```rust
pub fn normalize_sentence(s: &str) -> String;           // chữ thường, nháy chuẩn, bỏ dấu câu cuối, gộp khoảng trắng
pub fn matches_signature(sig: &str, en: &str) -> bool;
pub fn contains_token(en: &str, form: &str) -> bool;    // theo ranh giới từ, không phân biệt hoa thường
pub fn max_words_for(cefr: Cefr) -> usize;              // A1 8, A2 10, B1 12, B2 15, C1 18, C2 20
pub fn validate_generated(s: &GeneratedSentence, p: &Pattern, w: &Word) -> Result<(), Reject>;
pub fn build_blank(en: &str, target_form: &str) -> Option<String>;   // thay lần xuất hiện đầu bằng ___
pub fn shuffle_tokens(en: &str, seed: u64) -> Vec<String>;           // luôn khác thứ tự gốc
```

`validate_generated` từ chối khi: nhiều hơn một câu (nhiều hơn một dấu kết thúc), vượt `max_words_for`, không khớp `signature`, thiếu `target_form` trong câu, `vi` hoặc `context_vi` rỗng, hoặc `context_vi` chứa nguyên câu tiếng Anh.

**DoD:** Test cho từng lý do từ chối; mỗi trong 12 chữ ký có ít nhất một ví dụ khớp và một ví dụ không khớp (ví dụ “I need to go” khớp 1@1; “I went home” không khớp 11@1); dấu nháy cong được chuẩn hóa; `shuffle_tokens` không bao giờ trả đúng thứ tự gốc (trừ câu một từ, khi đó câu bị loại khỏi bài `reorder`).

### T3.4 Ngân hàng câu (`services::sentence_bank`)

`ensure_sentences(pairs, min_per_pair = 2)`: tìm các cặp (từ, mẫu) còn thiếu câu, gom theo từ (tối đa 10 từ mỗi lần), gọi LLM bằng prompt 7.1, kiểm tra từng câu bằng `validate_generated`, chỉ lưu câu hợp lệ (bỏ qua câu trùng `en_key`). Nhà cung cấp lỗi thì trả báo cáo, không ném lỗi.

Dự phòng theo thứ tự: câu trong `sentences` → ví dụ trong `words.examples` có chứa từ và **khớp chữ ký** của một mẫu trong `fit_patterns` của từ (câu đó dùng cho mẫu vừa khớp) → ví dụ seed của mẫu (không gắn từ).

**DoD:** LLM giả trả hỗn hợp câu đúng và sai thì chỉ câu đúng được lưu; chạy hai lần không tạo trùng; LLM lỗi thì dự phòng hoạt động; ví dụ của từ khớp chữ ký thì được gán đúng mẫu.

### T3.5 Bộ dựng phiên (`services::pattern_session`)

Phần thuần, test không cần DB:

- `choose_new_pattern(...)`: theo thứ tự ý định, bỏ mẫu đã trồng và mẫu chưa đủ `min_words_per_new_pattern` từ phù hợp, tôn trọng `new_patterns_per_day`.
- `plan_session(...) -> Vec<Slot>`: xếp bài theo mục 4.5, chọn dạng bài theo bảng cấp ở mục 4.3.
- `build_exercise(slot, sentence, other_intent_sentences) -> Exercise`: dựng cả 5 dạng bài.

Phần nối DB: `build_session`: nạp trạng thái, gọi `plan_session`, gọi `ensure_sentences` **một lần** cho mọi cặp còn thiếu, rồi dựng danh sách bài.

**DoD:** Test: chưa đủ từ thì không mở mẫu mới; thứ tự mở theo ý định; không mở quá số mẫu mới mỗi ngày; mẫu đến hạn bị cắt ở 3 mẫu và mỗi mẫu 2 bài; lỗi chưa giải quyết bị cắt ở 3; cùng một từ không xuất hiện hai lần trong phiên khi còn lựa chọn khác; 4 lựa chọn của `pick_intent` thuộc 4 ý định khác nhau và đúng một đáp án; dạng bài đúng theo cấp; số bài không vượt `pattern_session_size`; không có gì để học thì trả danh sách rỗng kèm lý do.

### T3.6 Chấm câu (`services::pattern_grade`)

Theo mục 4.4: từ chối câu quá ngắn, so khớp đáp án mẫu cho `translate`, kiểm tra trần `ai_grading_daily_cap` (đọc `daily_stats.ai_gradings`, chỉ tăng sau khi nhận kết quả AI hợp lệ), gọi LLM với prompt 7.2, kiểm tra JSON và `error_tags`, tạo `mistakes` khi sai. Hết trần hoặc mọi provider lỗi thì trả `source = unavailable` kèm `reference`.

**DoD:** Test với LLM giả: đúng; sai và tạo `mistakes`; JSON hỏng thì thử provider khác rồi `unavailable`; hết trần thì không gọi LLM; `translate` khớp đáp án mẫu thì không gọi LLM; câu rỗng hoặc một từ thì `400`; `error_tags` lạ bị loại.

### T3.7 Endpoint

Cài đủ các route ở mục 6. `plant` chèn `pattern_progress` có unique index, `result` dùng `find_one_and_update` với điều kiện `last_result_id != result_id` (chỉ khi dữ liệu thật sự đổi mới tăng `daily_stats`). `result` đánh dấu `resolved_at` cho các `mistakes` được gửi kèm, chỉ chấp nhận mã lỗi thuộc đúng mẫu đó. Cập nhật `GET /api/stats/today` và `compute_streak` (mục 5).

**DoD:** Test tích hợp với store giả: `plant` hai lần thì thống kê chỉ tăng một lần; `result` hai lần cùng `result_id` thì `reps` chỉ tăng một lần; giải quyết lỗi đúng mẫu; `GET /api/intents` đúng cấu trúc; lọc `GET /api/mistakes`; `PUT /api/settings` ngoài khoảng trả `400`; ngày chỉ học mẫu câu vẫn giữ streak.

### T3.8 Frontend: mở rộng `web/engine.js`

Thêm vào engine thuần (có test `node --test`): `normalizeSentence`, `createPatternSession(items)`, `submitPatternAnswer`. Quy tắc: bài tự chấm sai thì quay lại hàng đợi sau 3 bài; bài AI chấm sai (hoặc tự chấm sai) thì đánh dấu xong, không hỏi lại; kết quả của một mẫu là `first_try_correct` khi mọi bài của mẫu đó đúng lần đầu; mẫu mới đủ 3 bài đúng thì phát sự kiện `pattern_plant`; mẫu đến hạn xong thì phát `pattern_result`. `Outbox` hỗ trợ thêm các loại sự kiện `pattern_plant`, `pattern_result`, `mistake`.

**DoD:** Test cho từng quy tắc trên, cộng: `reorder` chấp nhận đúng chuỗi sau chuẩn hóa và từ chối chuỗi lệch; sự kiện được gửi lại sau lỗi mạng mà không trùng.

### T3.9 Giao diện luyện mẫu câu (`patterns.html`, `patterns.js`)

- Thẻ mẫu mới theo mục 4.1.
- `pick_intent`: thẻ tình huống tiếng Việt và 4 lựa chọn tiếng Anh; sau khi trả lời, hiện ý định của từng lựa chọn và nút nghe.
- `fill_blank`: câu có ô trống, bản dịch VI, ô gõ, luật “Gần đúng” của F1.
- `reorder`: chạm các mảnh để xếp, chạm lại để bỏ ra, nút “Kiểm tra”.
- `translate` và `compose`: ô nhập nhiều dòng, nút gửi, trạng thái “AI đang chấm…” (hết 45 giây coi là `unavailable`), bảng kết quả gồm câu đã sửa, giải thích tiếng Việt, nhãn lỗi dạng chip. Khi `unavailable` thì hiện đáp án mẫu và hai nút tự chấm.
- Sau mỗi bài đều có nút nghe cả câu bằng giọng trình duyệt.
- Thanh tiến độ, màn tóm tắt cuối phiên (mẫu mới trồng, mẫu đã ôn, số lỗi mới, số lượt AI còn lại).

**DoD:** Làm trọn một phiên trên điện thoại gồm cả 5 dạng bài, gồm một lần ép AI không khả dụng (đặt trần bằng 0).

### T3.10 Thư viện ý định, trang chủ, cài đặt

- `intents.html`: danh sách ý định → mẫu với cấp, hạn ôn, số từ phù hợp; bấm vào mẫu xem ví dụ seed; mục “Lỗi cần làm lại” liệt kê `mistakes` chưa giải quyết (câu đã sửa và giải thích).
- `index.html`: thêm thẻ “Luyện mẫu câu” (số mẫu đến hạn, có mẫu mới hay không, số lỗi chưa giải quyết) và nút bắt đầu.
- `settings.html`: 4 cài đặt mới.

**DoD:** Hôm sau các mẫu đến hạn hiện đúng; số lỗi khớp `GET /api/mistakes`.

### T3.11 Tài liệu

Cập nhật README: luồng F2, trần AI, cách dự phòng khi hết quota, và mục “Nợ kỹ thuật”.

**DoD:** README đủ để chạy local và hiểu F2 mà không cần đọc plan.

## 9. Nghiệm thu cuối Sprint 3

- [ ] `cargo test --workspace` và `node --test "web/*.test.js"` xanh; CI xanh.
- [ ] Seed đúng 7 ý định và 12 mẫu; mỗi chữ ký khớp ví dụ seed của mẫu.
- [ ] Có ít nhất 3 từ đã trồng phù hợp thì mở được mẫu đầu tiên; thẻ mẫu hiện **ý định trước**, rồi cấu trúc, ghi chú, ví dụ có nút nghe.
- [ ] Phiên đầu có đúng 3 bài trồng (`pick_intent`, `fill_blank`, `reorder`); sau phiên `pattern_progress` có cấp 1, hạn 00:00 ngày mai giờ Việt Nam.
- [ ] Xem ngẫu nhiên 20 câu trong `sentences`: câu tự nhiên, đúng mẫu, đúng từ mục tiêu, `context_vi` không lộ đáp án. Câu nào kém thì ghi lại để chỉnh prompt 7.1.
- [ ] `translate` trùng đáp án mẫu thì không có request LLM trong log.
- [ ] `compose` sai: thấy câu đã sửa, giải thích tiếng Việt, nhãn lỗi; có bản ghi `mistakes`; bài đó không bị hỏi lại trong phiên; hôm sau cặp (mẫu, từ) đó được hỏi lại bằng câu khác và giải quyết được.
- [ ] Đặt `ai_grading_daily_cap = 0` (hoặc tắt key LLM): phiên vẫn chạy trọn, hiện đáp án mẫu và nút tự chấm.
- [ ] Hôm sau: mẫu đến hạn đúng; đúng cả 2 bài thì lên cấp 2, hạn 3 ngày; sai thì về cấp 1, hạn ngày mai.
- [ ] Streak giữ nguyên với ngày chỉ học mẫu câu.
- [ ] Phiên chỉ gồm `pick_intent`, `fill_blank`, `reorder` với câu đã cache không phát sinh request LLM.
- [ ] Render ngủ giữa phiên rồi mở lại: kết quả gửi bù thành công, không đếm đôi.

## 10. Sprint 4: Thư viện tình huống (thiết kế)

Phần này ở mức thiết kế để thống nhất hướng đi; bản đặc tả cho agent (giống mục 8) sẽ được viết sau khi Sprint 3 chạy thật và bạn trả lời các câu hỏi ở mục 10.6.

### 10.1 Mục tiêu và nguyên tắc

- **Tình huống là đơn vị học.** Mở app thấy “Tình huống hôm nay” thay vì danh sách từ rời. Một tình huống gói đủ ý định, khung chỗ trống, chunk, từ nối, cách nói tự nhiên và một hội thoại để đóng vai.
- **Tái dùng tối đa.** Chunk, từ nối và cách nói tự nhiên là các mục của `words` nên đi qua engine F1 (thẻ, luyện tập, SRS, phát âm); ý định và mẫu câu dùng lại F2.
- **AI sinh, bạn duyệt.** Mỗi tình huống là một “gói” do AI sinh một lần ở trạng thái `draft`; chỉ gói đã duyệt (`reviewed`) mới được học.
- **Hội thoại không cần AI.** Bước đóng vai ở Sprint 4 chạy theo kịch bản có sẵn; chat AI tự do với nhân vật phim để Sprint 5.

### 10.2 Data model dự kiến

`words.kind` nhận `word` (mặc định, dữ liệu cũ), `chunk`, `connector`, `natural_expression`. Collection `situations` (mới):

```json
{
  "code": "coffee_shop_order", "name_vi": "Gọi đồ uống ở quán cà phê", "cefr": "A1",
  "topics": ["food_drink"], "goal_vi": "Gọi một ly cà phê, nói cỡ, và trả tiền",
  "steps": [{
    "intent": "state_need", "pattern_codes": ["2@1"],
    "frame": [
      { "slot": "drink", "label_vi": "Đồ uống", "examples": ["a black coffee", "a latte"] },
      { "slot": "size", "label_vi": "Cỡ", "examples": ["small", "large"] },
      { "slot": "for_here", "label_vi": "Tại chỗ hay mang đi", "examples": ["for here", "to go"] }
    ]
  }],
  "word_ids": ["ObjectId"],
  "dialogue": [
    { "speaker": "other", "en": "Hi, what can I get for you?", "vi": "..." },
    { "speaker": "me", "intent": "state_need", "accept_sentence_ids": ["ObjectId"] }
  ],
  "status": "draft"
}
```

Thêm `situation_progress` (tiến độ và SRS cho từng tình huống, dùng lại `SrsState`).

### 10.3 Luồng học một tình huống

*Diagram: Một tình huống đi qua đủ 8 lớp rồi kết thúc bằng hội thoại (một tình huống · 6 bước, chạm 8 lớp của khung)*

Mỗi bước chạm một hoặc nhiều lớp của khung; bước 6 là hội thoại theo kịch bản không cần AI, và chat AI ở Sprint 5 sẽ nối tiếp vào đó.

1. **Mở tình huống:** bối cảnh và mục tiêu cần đạt (lớp 1).
2. **Chunk và từ cần thiết:** học nguyên cụm như “Can I get a…” bằng engine F1 (lớp 5).
3. **Ý định và mẫu câu:** các ý định của tình huống, điền khung chỗ trống (món gì, cỡ nào, tại chỗ hay mang đi) và luyện F2 giới hạn trong các ý định đó (lớp 2, 3, 4).
4. **Từ nối:** hai đến ba từ nối học trong ngữ cảnh (lớp 6).
5. **Cách nói tự nhiên:** hai đến ba cách nói bản xứ, bài `pick_natural` chọn câu nghe tự nhiên hơn (lớp 7).
6. **Hội thoại kịch bản:** đóng vai “tôi”, mỗi lượt chọn hoặc điền câu của mình, người kia đáp theo kịch bản; hoàn thành mục tiêu thì xong tình huống (lớp 8).

### 10.4 Sinh nội dung và duyệt

Một gói tình huống tốn khoảng 1–2 request LLM (một cho khung, ý định, chunk; một cho từ nối, cách nói tự nhiên và hội thoại), kiểm tra bằng code như `sentence_check` trước khi lưu `draft`. Trang duyệt cho phép sửa hoặc xóa từng mục rồi bấm “Duyệt”.

15 tình huống khởi đầu mức A1–A2: gọi đồ uống ở quán cà phê; mua đồ ở cửa hàng; hỏi đường; đặt phòng khách sạn; làm thủ tục ở sân bay; đi taxi; gọi món ở nhà hàng; tự giới thiệu và làm quen; đặt lịch hẹn với bác sĩ; mua vé tàu xe; mua sắm ở siêu thị; nói về công việc hằng ngày; nhờ hàng xóm giúp; hỏi giờ và lịch trình; đổi hoặc trả hàng.

### 10.5 Task dự kiến

| Task | Nội dung |
| --- | --- |
| T4.1 | Model và migration: `words.kind`, `situations`, `situation_progress` |
| T4.2 | Sinh gói tình huống bằng AI, kiểm tra, lưu `draft` |
| T4.3 | Trang duyệt gói: sửa, xóa từng mục, đánh dấu `reviewed` |
| T4.4 | Nhập gói vào kho: tạo `words` kiểu chunk, connector, natural\_expression (liên kết với tình huống) |
| T4.5 | Dạng bài mới: `fill_frame` (điền khung), `pick_natural` |
| T4.6 | Engine và giao diện hội thoại kịch bản |
| T4.7 | Luồng “Tình huống hôm nay”, SRS cho tình huống, trang thư viện tình huống |
| T4.8 | Nghiệm thu và tài liệu |

### 10.6 Câu hỏi cần chốt sau Sprint 3

1. Bắt đầu với bao nhiêu tình huống, và nên ưu tiên theo nhu cầu nào của bạn (du lịch, công việc hay sinh hoạt)?
2. Duyệt tay từng gói có chấp nhận được không, hay cho tự duyệt khi gói vượt qua kiểm tra bằng code?
3. Hội thoại kịch bản cần nhiều nhánh (người kia nói khác nhau mỗi lần) hay một đường chính là đủ ở Sprint 4?

## 11. Quy tắc cho agent và thứ tự thực hiện

1. Làm đúng thứ tự T3.1 → T3.11. Không làm trước việc của Sprint 4, không thêm tính năng ngoài tài liệu.
2. Mỗi task một commit; logic nghiệp vụ là hàm thuần có test trước khi nối vào HTTP; không gọi mạng thật trong test (LLM dùng bản giả).
3. Chữ ký mẫu câu, trần AI, tập `error_tags` đặt trong code ở một nơi duy nhất, không rải rác.
4. Tài liệu chính thức của dịch vụ bên ngoài khác mô tả ở đây thì làm theo tài liệu chính thức và ghi chú lại trong PR.
5. Kết thúc sprint, agent gửi: bảng ánh xạ từng gạch DoD sang tên test, danh sách điểm lệch so với plan, và danh sách nợ kỹ thuật. Không cần chờ PO nhắc.
6. PO xem 20 câu mẫu trong `sentences` và 12 `note_vi` trước khi nghiệm thu; chất lượng nội dung AI được quyết định bằng đọc thật, không chỉ bằng test.
