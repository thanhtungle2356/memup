use crate::db::{words_collection, DbError};
use crate::models::{Word, WordSource, WordStatus};
use crate::taxonomy::{is_stopword, normalize_word_key};
use bson::doc;
use chrono::Utc;
use mongodb::{options::UpdateOptions, Database};
use scraper::{Html, Selector};
use std::collections::HashSet;
use thiserror::Error;

pub const DEFAULT_PREPEDU_URL: &str =
    "https://prepedu.com/vi/blog/1000-tu-vung-tieng-anh-thong-dung";

#[derive(Debug, Error)]
pub enum PrepeduError {
    #[error("HTTP error fetching PREP page: {0}")]
    Http(#[from] reqwest::Error),
    #[error("IO error reading HTML file: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Db(#[from] DbError),
    #[error("mongodb error: {0}")]
    Mongo(#[from] mongodb::error::Error),
    #[error("bson serialization error: {0}")]
    Bson(#[from] bson::ser::Error),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrepeduRow {
    pub word: String,
    pub word_key: String,
    pub ipa: Option<String>,
    pub meaning_vi: String,
    pub source_order: i64,
    pub status: WordStatus,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrepeduImportReport {
    pub total_rows: usize,
    pub inserted: usize,
    pub already_exists: usize,
    pub skipped_stopwords: usize,
}

pub async fn fetch_prepedu_html(url: &str) -> Result<String, PrepeduError> {
    let client = reqwest::Client::builder()
        .user_agent("memup-cli/0.1")
        .build()?;
    let html = client
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    Ok(html)
}

/// Pure HTML parser for PREP's 1000 common English words table(s).
pub fn parse_prepedu_html(html: &str) -> Vec<PrepeduRow> {
    let document = Html::parse_document(html);
    let table_sel = Selector::parse("table").expect("valid selector");
    let tr_sel = Selector::parse("tr").expect("valid selector");
    let td_sel = Selector::parse("td").expect("valid selector");

    let mut rows = Vec::new();
    let mut seen_keys = HashSet::new();
    let mut order: i64 = 0;

    for table in document.select(&table_sel) {
        for tr in table.select(&tr_sel) {
            let cells: Vec<String> = tr
                .select(&td_sel)
                .map(|td| collapse_whitespace(&td.text().collect::<Vec<_>>().join(" ")))
                .collect();

            if cells.len() < 3 {
                continue;
            }

            // Support both [word, ipa, meaning] and [index, word, ipa, meaning].
            let (raw_word, raw_ipa, raw_meaning) = if cells.len() >= 4
                && cells[0].chars().all(|c| c.is_ascii_digit())
                && !cells[0].is_empty()
            {
                (&cells[1], &cells[2], &cells[3])
            } else {
                (&cells[0], &cells[1], &cells[2])
            };

            // Skip alphabet divider rows where cell 2 and cell 3 are both empty (e.g. "A", "", "").
            if raw_ipa.is_empty() && raw_meaning.is_empty() {
                continue;
            }

            // Skip table header rows.
            if is_header_row(raw_word, raw_ipa, raw_meaning) {
                continue;
            }

            let word = normalize_prepedu_word(raw_word);
            if word.is_empty() {
                continue;
            }
            let word_key = normalize_word_key(&word);
            if word_key.is_empty() || !seen_keys.insert(word_key.clone()) {
                continue;
            }

            let ipa = normalize_ipa(raw_ipa);
            let meaning_vi = normalize_meaning_vi(raw_meaning);
            if meaning_vi.is_empty() {
                continue;
            }

            order += 1;
            let status = if is_stopword(&word_key) {
                WordStatus::Skip
            } else {
                WordStatus::Queued
            };

            rows.push(PrepeduRow {
                word,
                word_key,
                ipa,
                meaning_vi,
                source_order: order,
                status,
            });
        }
    }

    rows
}

fn is_header_row(c0: &str, c1: &str, c2: &str) -> bool {
    let l0 = c0.to_ascii_lowercase();
    let l1 = c1.to_ascii_lowercase();
    let l2 = c2.to_ascii_lowercase();
    l0.contains("từ vựng")
        || l0 == "word"
        || l0 == "vocabulary"
        || l1.contains("phiên âm")
        || l1 == "ipa"
        || l2.contains("nghĩa")
        || l2 == "meaning"
}

pub fn normalize_prepedu_word(raw: &str) -> String {
    // Example: "according (to)" -> "according to"
    let cleaned = raw.replace(['(', ')'], " ");
    collapse_whitespace(&cleaned)
}

pub fn normalize_ipa(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let inner = trimmed
        .strip_prefix('/')
        .unwrap_or(trimmed)
        .strip_suffix('/')
        .unwrap_or_else(|| trimmed.strip_prefix('/').unwrap_or(trimmed))
        .trim();
    if inner.is_empty() {
        return None;
    }
    Some(format!("/{inner}/"))
}

pub fn normalize_meaning_vi(raw: &str) -> String {
    let trimmed = collapse_whitespace(raw);
    trimmed.trim_end_matches('.').trim().to_string()
}

fn collapse_whitespace(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub async fn import_prepedu_rows(
    db: &Database,
    rows: &[PrepeduRow],
    dry_run: bool,
) -> Result<PrepeduImportReport, PrepeduError> {
    let mut report = PrepeduImportReport {
        total_rows: rows.len(),
        skipped_stopwords: rows.iter().filter(|r| r.status == WordStatus::Skip).count(),
        ..Default::default()
    };

    if dry_run {
        report.inserted = rows.len();
        return Ok(report);
    }

    let coll = words_collection(db);
    let now = Utc::now();
    let opts = UpdateOptions::builder().upsert(true).build();

    for row in rows {
        let word_doc = Word {
            id: None,
            word: row.word.clone(),
            word_key: row.word_key.clone(),
            lemma: None,
            ipa: row.ipa.clone(),
            meaning_vi: row.meaning_vi.clone(),
            meaning_vi_ai: None,
            definition_en: None,
            pos: None,
            examples: Vec::new(),
            collocations: Vec::new(),
            fit_patterns: Vec::new(),
            cefr: None,
            cefr_source: None,
            tracks: Vec::new(),
            topics: Vec::new(),
            audio_url: None,
            source: WordSource::Prepedu,
            source_ref: None,
            source_order: Some(row.source_order),
            memrise: None,
            status: row.status,
            labeled: false,
            enriched: false,
            enrich_attempts: 0,
            created_at: now,
            updated_at: now,
        };

        let bson_doc = bson::to_document(&word_doc)?;
        let res = coll
            .update_one(
                doc! { "word_key": &row.word_key },
                doc! { "$setOnInsert": bson_doc },
            )
            .with_options(opts.clone())
            .await?;

        if res.upserted_id.is_some() {
            report.inserted += 1;
        } else {
            report.already_exists += 1;
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_HTML: &str = r#"
    <html><body>
      <table>
        <tr><td>Từ vựng</td><td>Phiên âm</td><td>Nghĩa tiếng Việt</td></tr>
        <tr><td>A</td><td></td><td></td></tr>
        <tr><td>according (to)</td><td> / əˈkɔːrdɪŋ tuː / </td><td>theo như.</td></tr>
        <tr><td>start</td><td>stɑːr</td><td>bắt đầu.</td></tr>
        <tr><td>the</td><td>/ðə/</td><td>mạo từ xác định</td></tr>
        <tr><td>only-two-cells</td><td>/x/</td></tr>
      </table>
    </body></html>
    "#;

    #[test]
    fn parses_sample_prepedu_html_correctly() {
        let rows = parse_prepedu_html(SAMPLE_HTML);
        assert_eq!(rows.len(), 3);

        assert_eq!(rows[0].word, "according to");
        assert_eq!(rows[0].word_key, "according to");
        assert_eq!(rows[0].ipa.as_deref(), Some("/əˈkɔːrdɪŋ tuː/"));
        assert_eq!(rows[0].meaning_vi, "theo như");
        assert_eq!(rows[0].source_order, 1);
        assert_eq!(rows[0].status, WordStatus::Queued);

        assert_eq!(rows[1].word, "start");
        assert_eq!(rows[1].ipa.as_deref(), Some("/stɑːr/"));
        assert_eq!(rows[1].meaning_vi, "bắt đầu");
        assert_eq!(rows[1].source_order, 2);
        assert_eq!(rows[1].status, WordStatus::Queued);

        assert_eq!(rows[2].word, "the");
        assert_eq!(rows[2].status, WordStatus::Skip);
    }
}
