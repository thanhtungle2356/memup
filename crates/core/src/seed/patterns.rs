use crate::db::{patterns_collection, DbError};
use crate::models::{ExampleSentence, Pattern};
use bson::doc;
use mongodb::{options::ReplaceOptions, Database};
use tracing::info;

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
        },
    ]
}

/// Upsert all 12 seed patterns by `code`. Safe to run repeatedly.
pub async fn seed_patterns(db: &Database) -> Result<usize, DbError> {
    let coll = patterns_collection(db);
    let patterns = default_patterns();
    let count = patterns.len();
    for pattern in patterns {
        let opts = ReplaceOptions::builder().upsert(true).build();
        coll.replace_one(doc! { "code": &pattern.code }, &pattern)
            .with_options(opts)
            .await?;
    }
    info!(count, "seed patterns upserted");
    Ok(count)
}

/// Auto-seed patterns on server startup if the collection is empty.
pub async fn ensure_patterns_seeded(db: &Database) -> Result<(), DbError> {
    let coll = patterns_collection(db);
    if coll.estimated_document_count().await? == 0 {
        seed_patterns(db).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taxonomy::is_valid_pos;
    use std::collections::HashSet;

    #[test]
    fn default_patterns_has_12_unique_valid_entries() {
        let patterns = default_patterns();
        assert_eq!(patterns.len(), 12);
        let mut codes = HashSet::new();
        for p in &patterns {
            assert!(codes.insert(p.code.clone()), "duplicate code {}", p.code);
            assert_eq!(p.level, 1);
            assert_eq!(p.cefr_range, vec!["A1", "A2"]);
            assert_eq!(p.examples.len(), 2);
            for ex in &p.examples {
                assert!(!ex.en.trim().is_empty());
                assert!(!ex.vi.trim().is_empty());
            }
            for pos in &p.fits_pos {
                assert!(is_valid_pos(pos));
            }
        }
    }
}
