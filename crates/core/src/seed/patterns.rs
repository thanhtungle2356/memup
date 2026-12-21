use crate::db::{
    intents_collection, patterns_collection, sentences_collection, DbError, COLL_PATTERNS,
};
use crate::models::{ExampleSentence, Intent, Pattern, Register, Sentence, SentenceSource};
use crate::services::sentence_check::PATTERN_6_1_SIGNATURE;
use bson::{doc, Document};
use chrono::Utc;
use mongodb::{options::UpdateOptions, Database};
use tracing::info;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SeedReport {
    pub intents: usize,
    pub patterns: usize,
    pub sentences: usize,
}

pub fn default_intents() -> Vec<Intent> {
    vec![
        Intent {
            code: "state_need".to_string(),
            name_vi: "Nêu nhu cầu".to_string(),
            goal_vi: "Khi cần hoặc muốn có thứ gì, làm việc gì".to_string(),
            order: 1,
            level: 1,
            patterns: vec!["1@1".to_string(), "2@1".to_string()],
        },
        Intent {
            code: "ask_help".to_string(),
            name_vi: "Nhờ giúp đỡ".to_string(),
            goal_vi: "Khi nhờ người khác làm gì cho mình".to_string(),
            order: 2,
            level: 1,
            patterns: vec!["3@1".to_string()],
        },
        Intent {
            code: "ask_permission".to_string(),
            name_vi: "Xin phép".to_string(),
            goal_vi: "Khi muốn làm gì đó và cần người khác đồng ý".to_string(),
            order: 3,
            level: 1,
            patterns: vec!["4@1".to_string()],
        },
        Intent {
            code: "offer_help".to_string(),
            name_vi: "Đề nghị giúp".to_string(),
            goal_vi: "Khi muốn giúp người khác".to_string(),
            order: 4,
            level: 1,
            patterns: vec!["8@1".to_string()],
        },
        Intent {
            code: "share_plans".to_string(),
            name_vi: "Nói dự định và kế hoạch".to_string(),
            goal_vi: "Khi nói về điều sắp làm".to_string(),
            order: 5,
            level: 1,
            patterns: vec!["5@1".to_string(), "6@1".to_string()],
        },
        Intent {
            code: "state_obligation".to_string(),
            name_vi: "Nêu việc phải làm".to_string(),
            goal_vi: "Khi nói mình cần/phải làm việc gì".to_string(),
            order: 6,
            level: 1,
            patterns: vec!["7@1".to_string()],
        },
        Intent {
            code: "recount_past".to_string(),
            name_vi: "Kể chuyện đã qua".to_string(),
            goal_vi: "Khi kể về chuyến thăm, việc mua sắm, nơi đã đến, việc đã không làm"
                .to_string(),
            order: 7,
            level: 1,
            patterns: vec![
                "9@1".to_string(),
                "10@1".to_string(),
                "11@1".to_string(),
                "12@1".to_string(),
            ],
        },
    ]
}

pub fn default_patterns() -> Vec<Pattern> {
    let cefr_a1_a2 = vec!["A1".to_string(), "A2".to_string()];
    vec![
        Pattern {
            code: "1@1".to_string(),
            name_vi: "Nêu nhu cầu".to_string(),
            structure: "I need + N / to V".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "I need a new phone.".to_string(),
                    vi: "Tôi cần một chiếc điện thoại mới.".to_string(),
                },
                ExampleSentence {
                    en: "I need to rest now.".to_string(),
                    vi: "Tôi cần nghỉ ngơi bây giờ.".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["noun".to_string(), "verb".to_string()],
            intent: "state_need".to_string(),
            register: Register::Neutral,
            signature: r"\bneeds?\b".to_string(),
            note_vi: "Dùng để nói thẳng điều bạn cần trong đời sống hằng ngày; theo sau là danh từ hoặc 'to + động từ nguyên mẫu'.".to_string(),
        },
        Pattern {
            code: "2@1".to_string(),
            name_vi: "Nêu mong muốn lịch sự".to_string(),
            structure: "I'd like + N / to V".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "I'd like a black coffee.".to_string(),
                    vi: "Tôi muốn một ly cà phê đen.".to_string(),
                },
                ExampleSentence {
                    en: "I'd like to book a table.".to_string(),
                    vi: "Tôi muốn đặt một bàn.".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["noun".to_string(), "verb".to_string()],
            intent: "state_need".to_string(),
            register: Register::Polite,
            signature: r"\b(i'd|i would|we'd|we would) like\b".to_string(),
            note_vi: "Cách nói lịch sự hơn 'I want' hay 'I need', rất tự nhiên khi gọi món, mua sắm hoặc đặt dịch vụ.".to_string(),
        },
        Pattern {
            code: "3@1".to_string(),
            name_vi: "Nhờ giúp đỡ".to_string(),
            structure: "Could you + V…?".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "Could you help me with this bag?".to_string(),
                    vi: "Bạn có thể giúp tôi với cái túi này không?".to_string(),
                },
                ExampleSentence {
                    en: "Could you open the window?".to_string(),
                    vi: "Bạn có thể mở cửa sổ giúp tôi không?".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["verb".to_string()],
            intent: "ask_help".to_string(),
            register: Register::Polite,
            signature: r"\bcould you\b".to_string(),
            note_vi: "Dùng để nhờ người khác làm giúp một việc một cách lịch sự; động từ theo sau luôn ở dạng nguyên mẫu.".to_string(),
        },
        Pattern {
            code: "4@1".to_string(),
            name_vi: "Xin phép".to_string(),
            structure: "Can / May I + V…?".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "May I sit here?".to_string(),
                    vi: "Tôi ngồi đây được không?".to_string(),
                },
                ExampleSentence {
                    en: "Can I use your pen?".to_string(),
                    vi: "Tôi mượn bút của bạn được không?".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["verb".to_string()],
            intent: "ask_permission".to_string(),
            register: Register::Neutral,
            signature: r"\b(can|may|could) i\b".to_string(),
            note_vi: "Dùng khi xin phép làm gì đó; 'Can I' thân mật hằng ngày, còn 'May I' hoặc 'Could I' trang trọng hơn.".to_string(),
        },
        Pattern {
            code: "5@1".to_string(),
            name_vi: "Nói dự định".to_string(),
            structure: "I'm going to + V".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "I'm going to learn to drive.".to_string(),
                    vi: "Tôi định học lái xe.".to_string(),
                },
                ExampleSentence {
                    en: "I'm going to cook dinner tonight.".to_string(),
                    vi: "Tối nay tôi định nấu bữa tối.".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["verb".to_string()],
            intent: "share_plans".to_string(),
            register: Register::Neutral,
            signature: r"\bgoing to\b".to_string(),
            note_vi: "Diễn tả dự định cá nhân đã quyết từ trước; sau 'going to' luôn là động từ nguyên mẫu.".to_string(),
        },
        Pattern {
            code: "6@1".to_string(),
            name_vi: "Chia sẻ kế hoạch".to_string(),
            structure: "I'm + V-ing (tương lai gần)".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "I'm meeting my friend tonight.".to_string(),
                    vi: "Tối nay tôi sẽ gặp bạn.".to_string(),
                },
                ExampleSentence {
                    en: "I'm flying to Hanoi tomorrow.".to_string(),
                    vi: "Ngày mai tôi sẽ bay ra Hà Nội.".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["verb".to_string()],
            intent: "share_plans".to_string(),
            register: Register::Neutral,
            signature: PATTERN_6_1_SIGNATURE.to_string(),
            note_vi: "Dùng cho lịch hẹn hoặc kế hoạch đã chốt thời gian/địa điểm cụ thể, thường đi kèm mốc thời gian tương lai.".to_string(),
        },
        Pattern {
            code: "7@1".to_string(),
            name_vi: "Nêu việc cần làm".to_string(),
            structure: "I have to + V".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "I have to finish this report.".to_string(),
                    vi: "Tôi phải hoàn thành báo cáo này.".to_string(),
                },
                ExampleSentence {
                    en: "I have to wake up early tomorrow.".to_string(),
                    vi: "Ngày mai tôi phải dậy sớm.".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["verb".to_string()],
            intent: "state_obligation".to_string(),
            register: Register::Neutral,
            signature: r"\b(have|has) to\b".to_string(),
            note_vi: "Nói về việc bắt buộc phải làm do hoàn cảnh hoặc trách nhiệm; ngôi thứ ba số ít dùng 'has to'.".to_string(),
        },
        Pattern {
            code: "8@1".to_string(),
            name_vi: "Đề nghị giúp".to_string(),
            structure: "Let me + V / Shall I + V?".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "Let me carry that for you.".to_string(),
                    vi: "Để tôi mang cái đó giúp bạn.".to_string(),
                },
                ExampleSentence {
                    en: "Shall I call a taxi?".to_string(),
                    vi: "Để tôi gọi taxi nhé?".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["verb".to_string()],
            intent: "offer_help".to_string(),
            register: Register::Neutral,
            signature: r"\b(let me|shall i)\b".to_string(),
            note_vi: "Chủ động đề nghị giúp người khác; 'Let me' mang tính hành động ngay, còn 'Shall I' lịch sự hỏi ý kiến trước.".to_string(),
        },
        Pattern {
            code: "9@1".to_string(),
            name_vi: "Kể chuyến thăm".to_string(),
            structure: "I visited + place/person".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "I visited my grandparents last week.".to_string(),
                    vi: "Tuần trước tôi đã thăm ông bà.".to_string(),
                },
                ExampleSentence {
                    en: "I visited the museum on Sunday.".to_string(),
                    vi: "Chủ nhật tôi đã đi thăm bảo tàng.".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["noun".to_string()],
            intent: "recount_past".to_string(),
            register: Register::Neutral,
            signature: r"\bvisited\b".to_string(),
            note_vi: "Kể về nơi hoặc người bạn đã đến thăm trong quá khứ; không cần thêm 'to' sau 'visited'.".to_string(),
        },
        Pattern {
            code: "10@1".to_string(),
            name_vi: "Kể việc mua sắm".to_string(),
            structure: "I bought + N".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "I bought a jacket yesterday.".to_string(),
                    vi: "Hôm qua tôi đã mua một chiếc áo khoác.".to_string(),
                },
                ExampleSentence {
                    en: "I bought fresh fruit at the store.".to_string(),
                    vi: "Tôi đã mua trái cây tươi ở cửa hàng.".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["noun".to_string()],
            intent: "recount_past".to_string(),
            register: Register::Neutral,
            signature: r"\bbought\b".to_string(),
            note_vi: "Dùng quá khứ bất quy tắc 'bought' (của 'buy') để kể lại thứ bạn đã mua.".to_string(),
        },
        Pattern {
            code: "11@1".to_string(),
            name_vi: "Kể điểm đến".to_string(),
            structure: "I went to + place".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "I went to the market this morning.".to_string(),
                    vi: "Sáng nay tôi đã đi chợ.".to_string(),
                },
                ExampleSentence {
                    en: "I went to the gym after work.".to_string(),
                    vi: "Tôi đã đi phòng tập sau giờ làm.".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2.clone(),
            fits_pos: vec!["noun".to_string()],
            intent: "recount_past".to_string(),
            register: Register::Neutral,
            signature: r"\bwent to\b".to_string(),
            note_vi: "Kể lại địa điểm bạn đã đi tới; nhớ giữ giới từ 'to' trước tên nơi chốn (trừ 'home').".to_string(),
        },
        Pattern {
            code: "12@1".to_string(),
            name_vi: "Phủ định quá khứ".to_string(),
            structure: "I didn't + V".to_string(),
            examples: vec![
                ExampleSentence {
                    en: "I didn't bring my umbrella.".to_string(),
                    vi: "Tôi đã không mang ô.".to_string(),
                },
                ExampleSentence {
                    en: "I didn't sleep well last night.".to_string(),
                    vi: "Đêm qua tôi ngủ không ngon.".to_string(),
                },
            ],
            level: 1,
            cefr_range: cefr_a1_a2,
            fits_pos: vec!["verb".to_string()],
            intent: "recount_past".to_string(),
            register: Register::Neutral,
            signature: r"\b(didn't|did not)\b".to_string(),
            note_vi: "Nói về việc đã không xảy ra trong quá khứ; sau 'didn't' động từ luôn trở về dạng nguyên mẫu.".to_string(),
        },
    ]
}

fn seed_context_vi(pattern_code: &str, idx: usize) -> &'static str {
    match (pattern_code, idx) {
        ("1@1", 0) => {
            "Điện thoại cũ của bạn bị hỏng và bạn nói với bạn mình về nhu cầu mua máy mới."
        }
        ("1@1", 1) => "Bạn vừa làm việc cả ngày rất mệt và muốn dừng lại để hồi sức.",
        ("2@1", 0) => "Bạn đang đứng trước quầy quán cà phê và gọi đồ uống với nhân viên.",
        ("2@1", 1) => "Bạn gọi điện đến nhà hàng để giữ chỗ cho bữa tối.",
        ("3@1", 0) => "Bạn đang xách hành lý nặng và nhờ người đi cùng phụ một tay.",
        ("3@1", 1) => "Trong phòng hơi ngột ngạt và bạn nhờ người ngồi gần cửa sổ mở giúp.",
        ("4@1", 0) => "Bạn thấy một chiếc ghế trống cạnh người lạ và hỏi xem có ngồi được không.",
        ("4@1", 1) => "Bạn cần ghi nhanh thông tin nhưng quên mang viết nên hỏi mượn đồng nghiệp.",
        ("5@1", 0) => "Bạn chia sẻ với bạn bè mục tiêu cá nhân sắp tới liên quan đến việc đi lại.",
        ("5@1", 1) => "Bạn kể với người nhà dự định chuẩn bị bữa ăn chiều nay.",
        ("6@1", 0) => "Đồng nghiệp hỏi lịch tối nay và bạn nói về cuộc hẹn đã sắp xếp sẵn.",
        ("6@1", 1) => "Bạn kể với bạn mình về chuyến đi đã đặt vé vào ngày mai.",
        ("7@1", 0) => "Bạn giải thích lý do phải ở lại làm thêm vì hạn chót công việc.",
        ("7@1", 1) => "Bạn xin phép đi ngủ sớm vì lịch trình sáng mai bắt đầu rất sớm.",
        ("8@1", 0) => "Bạn thấy người đối diện đang bê đồ cồng kềnh và chủ động đỡ giúp.",
        ("8@1", 1) => "Trời sắp mưa khi khách chuẩn bị ra về và bạn đề nghị đặt xe giúp họ.",
        ("9@1", 0) => "Bạn kể lại dịp cuối tuần vừa rồi đã ghé thăm người thân trong gia đình.",
        ("9@1", 1) => "Đồng nghiệp hỏi cuối tuần bạn làm gì và bạn kể về điểm tham quan đã ghé.",
        ("10@1", 0) => "Bạn khoe với bạn bè món đồ mặc ngoài mới sắm hôm qua.",
        ("10@1", 1) => "Bạn kể cho người nhà biết mình vừa sắm thêm đồ ăn lành mạnh ở tiệm.",
        ("11@1", 0) => "Bạn kể lại nơi mình đã ghé đầu ngày để mua thực phẩm.",
        ("11@1", 1) => "Bạn chia sẻ thói quen rèn luyện sức khỏe sau giờ tan làm hôm qua.",
        ("12@1", 0) => "Trời bất chợt đổ mưa và bạn nhận ra mình quên mang vật che mưa theo.",
        ("12@1", 1) => "Sáng nay bạn trông hơi mệt và giải thích nguyên nhân từ đêm hôm trước.",
        _ => "Bạn nói một câu tiếng Anh tự nhiên trong tình huống giao tiếp hằng ngày.",
    }
}

pub(crate) fn normalize_seed_en_key(en: &str) -> String {
    let normalized = en.replace(['\u{2019}', '\u{2018}', '`'], "'");
    let collapsed = normalized
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    collapsed
        .trim_end_matches(['.', '?', '!'])
        .trim()
        .to_string()
}

pub fn default_seed_sentences() -> Vec<Sentence> {
    let now = Utc::now();
    let mut out = Vec::new();
    for p in default_patterns() {
        for (idx, ex) in p.examples.iter().enumerate() {
            out.push(Sentence {
                id: None,
                pattern_code: p.code.clone(),
                intent: p.intent.clone(),
                register: p.register,
                en: ex.en.clone(),
                en_key: normalize_seed_en_key(&ex.en),
                vi: ex.vi.clone(),
                context_vi: seed_context_vi(&p.code, idx).to_string(),
                target_word_id: None,
                target_form: None,
                cefr: Some("A1".to_string()),
                source: SentenceSource::Seed,
                created_at: now,
            });
        }
    }
    out
}

/// Upsert all 7 intents, 12 seed patterns (preserving existing fields via `$set`),
/// and 24 seed sentences (by unique `en_key`). Safe to run repeatedly.
pub async fn seed_patterns(db: &Database) -> Result<SeedReport, DbError> {
    let intent_coll = intents_collection(db);
    let intents = default_intents();
    for intent in &intents {
        let opts = UpdateOptions::builder().upsert(true).build();
        intent_coll
            .update_one(
                doc! { "code": &intent.code },
                doc! {
                    "$set": {
                        "code": &intent.code,
                        "name_vi": &intent.name_vi,
                        "goal_vi": &intent.goal_vi,
                        "order": intent.order as i32,
                        "level": intent.level as i32,
                        "patterns": &intent.patterns,
                    }
                },
            )
            .with_options(opts)
            .await?;
    }

    let pat_coll = patterns_collection(db);
    let patterns = default_patterns();
    for pattern in &patterns {
        let examples_bson = bson::to_bson(&pattern.examples).unwrap_or(bson::Bson::Array(vec![]));
        let opts = UpdateOptions::builder().upsert(true).build();
        pat_coll
            .update_one(
                doc! { "code": &pattern.code },
                doc! {
                    "$set": {
                        "code": &pattern.code,
                        "name_vi": &pattern.name_vi,
                        "structure": &pattern.structure,
                        "examples": examples_bson,
                        "level": pattern.level as i32,
                        "cefr_range": &pattern.cefr_range,
                        "fits_pos": &pattern.fits_pos,
                        "intent": &pattern.intent,
                        "register": pattern.register.as_str(),
                        "signature": &pattern.signature,
                        "note_vi": &pattern.note_vi,
                    }
                },
            )
            .with_options(opts)
            .await?;
    }

    let sent_coll = sentences_collection(db);
    let sentences = default_seed_sentences();
    for s in &sentences {
        let now_bson = bson::to_bson(&s.created_at).unwrap_or(bson::Bson::Null);
        let opts = UpdateOptions::builder().upsert(true).build();
        sent_coll
            .update_one(
                doc! { "en_key": &s.en_key },
                doc! {
                    "$set": {
                        "pattern_code": &s.pattern_code,
                        "intent": &s.intent,
                        "register": s.register.as_str(),
                        "en": &s.en,
                        "en_key": &s.en_key,
                        "vi": &s.vi,
                        "context_vi": &s.context_vi,
                        "target_word_id": bson::Bson::Null,
                        "target_form": bson::Bson::Null,
                        "cefr": s.cefr.as_deref().unwrap_or("A1"),
                        "source": "seed",
                    },
                    "$setOnInsert": {
                        "created_at": now_bson,
                    }
                },
            )
            .with_options(opts)
            .await?;
    }

    let report = SeedReport {
        intents: intents.len(),
        patterns: patterns.len(),
        sentences: sentences.len(),
    };
    info!(
        intents = report.intents,
        patterns = report.patterns,
        sentences = report.sentences,
        "seed intents, patterns, and seed sentences upserted"
    );
    Ok(report)
}

/// Compute a `$set` document containing ONLY fields missing or empty in `existing`.
/// Never overwrites existing non-empty `intent`, `register`, `signature`, or `note_vi`.
pub fn compute_pattern_backfill_doc(
    existing: &Document,
    default: &Pattern,
) -> (Document, Vec<&'static str>) {
    let mut set_doc = Document::new();
    let mut changed = Vec::new();

    let is_missing_or_empty = |key: &str| -> bool {
        match existing.get_str(key) {
            Ok(val) => val.trim().is_empty(),
            Err(_) => true,
        }
    };

    if is_missing_or_empty("intent") {
        set_doc.insert("intent", &default.intent);
        changed.push("intent");
    }
    if is_missing_or_empty("register") {
        set_doc.insert("register", default.register.as_str());
        changed.push("register");
    }
    if is_missing_or_empty("signature") {
        set_doc.insert("signature", &default.signature);
        changed.push("signature");
    }
    if is_missing_or_empty("note_vi") {
        set_doc.insert("note_vi", &default.note_vi);
        changed.push("note_vi");
    }

    (set_doc, changed)
}

/// Auto-seed intents, patterns, and seed sentences on server startup without overwriting
/// any customized `note_vi`, `intent`, `register`, or `signature` already present in MongoDB.
/// Logs every collection/document change performed.
pub async fn ensure_patterns_seeded(db: &Database) -> Result<(), DbError> {
    // 1. Intents: insert missing intents only ($setOnInsert), never overwrite existing ones.
    let intent_coll = intents_collection(db);
    let mut intents_inserted = Vec::new();
    for intent in default_intents() {
        let opts = UpdateOptions::builder().upsert(true).build();
        let res = intent_coll
            .update_one(
                doc! { "code": &intent.code },
                doc! {
                    "$setOnInsert": {
                        "code": &intent.code,
                        "name_vi": &intent.name_vi,
                        "goal_vi": &intent.goal_vi,
                        "order": intent.order as i32,
                        "level": intent.level as i32,
                        "patterns": &intent.patterns,
                    }
                },
            )
            .with_options(opts)
            .await?;
        if res.upserted_id.is_some() {
            intents_inserted.push(intent.code);
        }
    }
    if !intents_inserted.is_empty() {
        info!(intents = ?intents_inserted, "ensure_patterns_seeded: inserted missing intents");
    }

    // 2. Patterns: insert missing patterns, or backfill ONLY missing/empty fields on existing ones.
    let raw_patterns = db.collection::<Document>(COLL_PATTERNS);
    let pat_coll = patterns_collection(db);
    let mut patterns_inserted = Vec::new();
    for default in default_patterns() {
        match raw_patterns
            .find_one(doc! { "code": &default.code })
            .await?
        {
            None => {
                pat_coll.insert_one(&default).await?;
                patterns_inserted.push(default.code);
            }
            Some(existing_doc) => {
                let (set_doc, changed) = compute_pattern_backfill_doc(&existing_doc, &default);
                if !set_doc.is_empty() {
                    raw_patterns
                        .update_one(doc! { "code": &default.code }, doc! { "$set": set_doc })
                        .await?;
                    info!(
                        pattern_code = %default.code,
                        fields = ?changed,
                        "ensure_patterns_seeded: backfilled missing pattern fields"
                    );
                }
            }
        }
    }
    if !patterns_inserted.is_empty() {
        info!(patterns = ?patterns_inserted, "ensure_patterns_seeded: inserted missing patterns");
    }

    // 3. Seed sentences: insert missing seed sentences only ($setOnInsert).
    let sent_coll = sentences_collection(db);
    let mut sentences_inserted = 0usize;
    for s in default_seed_sentences() {
        let now_bson = bson::to_bson(&s.created_at).unwrap_or(bson::Bson::Null);
        let opts = UpdateOptions::builder().upsert(true).build();
        let res = sent_coll
            .update_one(
                doc! { "en_key": &s.en_key },
                doc! {
                    "$setOnInsert": {
                        "pattern_code": &s.pattern_code,
                        "intent": &s.intent,
                        "register": s.register.as_str(),
                        "en": &s.en,
                        "en_key": &s.en_key,
                        "vi": &s.vi,
                        "context_vi": &s.context_vi,
                        "target_word_id": bson::Bson::Null,
                        "target_form": bson::Bson::Null,
                        "cefr": s.cefr.as_deref().unwrap_or("A1"),
                        "source": "seed",
                        "created_at": now_bson,
                    }
                },
            )
            .with_options(opts)
            .await?;
        if res.upserted_id.is_some() {
            sentences_inserted += 1;
        }
    }
    if sentences_inserted > 0 {
        info!(
            count = sentences_inserted,
            "ensure_patterns_seeded: inserted missing seed sentences"
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taxonomy::is_valid_pos;
    use regex::RegexBuilder;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn default_intents_and_patterns_are_consistent() {
        let intents = default_intents();
        let patterns = default_patterns();
        assert_eq!(intents.len(), 7);
        assert_eq!(patterns.len(), 12);

        let intent_map: HashMap<&str, &Intent> =
            intents.iter().map(|i| (i.code.as_str(), i)).collect();
        assert_eq!(intent_map.len(), 7, "intent codes must be unique");

        let mut codes = HashSet::new();
        for p in &patterns {
            assert!(codes.insert(p.code.clone()), "duplicate code {}", p.code);
            assert_eq!(p.level, 1);
            assert_eq!(p.cefr_range, vec!["A1", "A2"]);
            assert_eq!(p.examples.len(), 2);
            assert!(
                !p.note_vi.trim().is_empty(),
                "missing note_vi for {}",
                p.code
            );
            for ex in &p.examples {
                assert!(!ex.en.trim().is_empty());
                assert!(!ex.vi.trim().is_empty());
            }
            for pos in &p.fits_pos {
                assert!(is_valid_pos(pos));
            }

            let intent = intent_map.get(p.intent.as_str()).unwrap_or_else(|| {
                panic!("pattern {} references unknown intent {}", p.code, p.intent)
            });
            assert!(
                intent.patterns.contains(&p.code),
                "intent {} does not list pattern {}",
                intent.code,
                p.code
            );

            if matches!(p.code.as_str(), "2@1" | "3@1") {
                assert_eq!(p.register, Register::Polite);
            } else {
                assert_eq!(p.register, Register::Neutral);
            }
        }
    }

    #[test]
    fn every_pattern_signature_compiles_and_matches_both_seed_examples() {
        for p in default_patterns() {
            let re = RegexBuilder::new(&p.signature)
                .case_insensitive(true)
                .build()
                .unwrap_or_else(|e| panic!("invalid regex for {}: {e}", p.code));
            for ex in &p.examples {
                let normalized = ex.en.replace(['\u{2019}', '\u{2018}', '`'], "'");
                assert!(
                    re.is_match(&normalized),
                    "signature '{}' for {} did not match example '{}'",
                    p.signature,
                    p.code,
                    ex.en
                );
            }
        }
    }

    #[test]
    fn default_seed_sentences_cover_all_examples_with_unique_en_keys() {
        let sentences = default_seed_sentences();
        assert_eq!(sentences.len(), 24);
        let mut keys = HashSet::new();
        for s in &sentences {
            assert!(
                keys.insert(s.en_key.clone()),
                "duplicate en_key {}",
                s.en_key
            );
            assert_eq!(s.source, SentenceSource::Seed);
            assert!(s.target_word_id.is_none());
            assert!(!s.context_vi.trim().is_empty());
            assert!(
                !s.context_vi.to_ascii_lowercase().contains(&s.en_key),
                "context_vi leaks English sentence for {}",
                s.pattern_code
            );
        }
    }

    #[test]
    fn compute_pattern_backfill_preserves_custom_note_vi_and_fills_only_missing_fields() {
        let default_p2 = default_patterns()
            .into_iter()
            .find(|p| p.code == "2@1")
            .unwrap();

        // Case 1: Sprint 1 doc missing all 4 new fields -> backfills all 4.
        let sprint1_doc = doc! {
            "code": "2@1",
            "name_vi": "Nêu mong muốn lịch sự",
            "structure": "I'd like + N / to V",
        };
        let (set_all, changed_all) = compute_pattern_backfill_doc(&sprint1_doc, &default_p2);
        assert_eq!(
            changed_all,
            vec!["intent", "register", "signature", "note_vi"]
        );
        assert_eq!(set_all.get_str("intent").unwrap(), "state_need");
        assert_eq!(set_all.get_str("register").unwrap(), "polite");
        assert_eq!(set_all.get_str("signature").unwrap(), default_p2.signature);
        assert_eq!(set_all.get_str("note_vi").unwrap(), default_p2.note_vi);

        // Case 2: Doc already has custom note_vi & intent -> only missing register/signature filled; custom note_vi preserved.
        let custom_doc = doc! {
            "code": "2@1",
            "intent": "custom_intent",
            "note_vi": "Ghi chú tùy chỉnh của PO",
        };
        let (set_partial, changed_partial) = compute_pattern_backfill_doc(&custom_doc, &default_p2);
        assert_eq!(changed_partial, vec!["register", "signature"]);
        assert!(!set_partial.contains_key("note_vi"));
        assert!(!set_partial.contains_key("intent"));

        // Case 3: Fully populated doc with custom note_vi -> no-op.
        let full_custom = doc! {
            "code": "2@1",
            "intent": "state_need",
            "register": "polite",
            "signature": r"\bi'd like\b",
            "note_vi": "Ghi chú tùy chỉnh của PO",
        };
        let (set_none, changed_none) = compute_pattern_backfill_doc(&full_custom, &default_p2);
        assert!(set_none.is_empty());
        assert!(changed_none.is_empty());
    }
}
