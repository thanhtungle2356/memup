use crate::db::{words_collection, DbError};
use crate::models::{CefrSource, MemriseMeta, Word, WordSource, WordStatus};
use crate::taxonomy::{is_stopword, normalize_word_key, Cefr};
use bson::doc;
use chrono::Utc;
use mongodb::Database;
use regex::Regex;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;
use tracing::warn;

#[derive(Debug, Error)]
pub enum MemriseError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON parse error in {file}: {source}")]
    Json {
        file: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("database error: {0}")]
    Db(#[from] DbError),
    #[error("mongodb error: {0}")]
    Mongo(#[from] mongodb::error::Error),
    #[error("bson error: {0}")]
    Bson(#[from] bson::ser::Error),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemrisePage {
    #[serde(default)]
    pub learnables: Vec<MemriseLearnable>,
    #[serde(default)]
    pub has_more_pages: Option<bool>,
    #[serde(default)]
    pub counts: Option<MemriseCounts>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemriseLearnable {
    pub learnable_id: String,
    pub learning_element: String,
    #[serde(default)]
    pub definition_element: Option<String>,
    #[serde(default)]
    pub audio_url: Option<String>,
    #[serde(default)]
    pub progress: Option<MemriseProgress>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemriseProgress {
    #[serde(default)]
    pub growth_level: Option<u32>,
    #[serde(default)]
    pub fully_grown: Option<bool>,
    #[serde(default)]
    pub learned: Option<bool>,
    #[serde(default)]
    pub last_answered_at: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemriseCounts {
    #[serde(default)]
    pub total: Option<usize>,
    #[serde(default)]
    pub learned: Option<usize>,
    #[serde(default)]
    pub marked_known: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemriseEntry {
    pub word: String,
    pub word_key: String,
    pub definition_en: Option<String>,
    pub audio_url: Option<String>,
    pub cefr: Cefr,
    pub status: WordStatus,
    pub meta: MemriseMeta,
}

#[derive(Debug, Clone, Default)]
pub struct LevelLoadResult {
    pub cefr: String,
    pub entries: Vec<MemriseEntry>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct LoadDirResult {
    pub levels: BTreeMap<Cefr, LevelLoadResult>,
    pub skipped_files: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LevelImportReport {
    pub cefr: String,
    pub total_entries: usize,
    pub inserted: usize,
    pub merged: usize,
    pub known: usize,
    pub skipped_stopwords: usize,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct MemriseImportReport {
    pub levels: Vec<LevelImportReport>,
    pub skipped_files: Vec<String>,
}

pub fn match_memrise_filename(file_name: &str) -> Option<Cefr> {
    let re = Regex::new(r"(?i)^(a1|a2|b1|b2|c1|c2)-\d{2}\.json$").expect("valid regex");
    let caps = re.captures(file_name)?;
    Cefr::parse(&caps[1])
}

pub fn load_memrise_dir(
    dir: &Path,
    expected_total_override: Option<usize>,
) -> Result<LoadDirResult, MemriseError> {
    let mut files_by_level: BTreeMap<Cefr, Vec<(String, PathBuf)>> = BTreeMap::new();
    let mut skipped_files = Vec::new();

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(cefr) = match_memrise_filename(name) {
            files_by_level
                .entry(cefr)
                .or_default()
                .push((name.to_string(), path));
        } else {
            warn!(
                file = name,
                "ignoring non-matching file in memrise directory"
            );
            skipped_files.push(name.to_string());
        }
    }

    let mut result = LoadDirResult {
        levels: BTreeMap::new(),
        skipped_files,
    };

    for (cefr, mut files) in files_by_level {
        files.sort_by_key(|a| a.0.to_ascii_lowercase());

        let mut pages = Vec::with_capacity(files.len());
        for (name, path) in &files {
            let content = fs::read_to_string(path)?;
            let page: MemrisePage =
                serde_json::from_str(&content).map_err(|source| MemriseError::Json {
                    file: name.clone(),
                    source,
                })?;
            pages.push((name.clone(), page));
        }

        let level_res = parse_memrise_pages(cefr, &pages, expected_total_override);
        result.levels.insert(cefr, level_res);
    }

    Ok(result)
}

/// Pure parser/deduplicator for a list of ordered Memrise pages belonging to one CEFR level.
pub fn parse_memrise_pages(
    cefr: Cefr,
    pages: &[(String, MemrisePage)],
    expected_total_override: Option<usize>,
) -> LevelLoadResult {
    let mut seen_learnable_ids = HashSet::new();
    let mut entries = Vec::new();
    let mut warnings = Vec::new();
    let mut expected_total: Option<usize> = None;

    for (file_name, page) in pages {
        if let Some(total) = page.counts.as_ref().and_then(|c| c.total) {
            expected_total = Some(total);
        }

        for item in &page.learnables {
            if !seen_learnable_ids.insert(item.learnable_id.clone()) {
                continue;
            }
            let word = item
                .learning_element
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let word_key = normalize_word_key(&word);
            if word_key.is_empty() {
                continue;
            }

            let learned = item.progress.as_ref().and_then(|p| p.learned);
            let status = if is_stopword(&word_key) {
                WordStatus::Skip
            } else if learned == Some(true) {
                WordStatus::Known
            } else {
                WordStatus::Queued
            };

            let meta = MemriseMeta {
                learnable_id: item.learnable_id.clone(),
                file: file_name.clone(),
                growth_level: item.progress.as_ref().and_then(|p| p.growth_level),
                fully_grown: item.progress.as_ref().and_then(|p| p.fully_grown),
                learned,
                last_answered_at: item
                    .progress
                    .as_ref()
                    .and_then(|p| p.last_answered_at.clone()),
            };

            entries.push(MemriseEntry {
                word,
                word_key,
                definition_en: item
                    .definition_element
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string),
                audio_url: item
                    .audio_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToString::to_string),
                cefr,
                status,
                meta,
            });
        }
    }

    if let Some(total) = expected_total_override.or(expected_total) {
        if entries.len() < total {
            warnings.push(format!(
                "{}: có {}/{} từ (thiếu {} từ), có thể thiếu trang cuối",
                cefr.as_str(),
                entries.len(),
                total,
                total - entries.len()
            ));
        }
    }

    if let Some((last_name, last_page)) = pages.last() {
        match last_page.has_more_pages {
            Some(true) => {
                warnings.push(format!(
                    "{}: file cuối '{}' vẫn có hasMorePages = true",
                    cefr.as_str(),
                    last_name
                ));
            }
            None if last_page.learnables.len() == 100 => {
                warnings.push(format!(
                    "{}: file cuối '{}' có đúng 100 từ và không có hasMorePages — có thể thiếu trang tiếp theo",
                    cefr.as_str(),
                    last_name
                ));
            }
            _ => {}
        }
    }

    LevelLoadResult {
        cefr: cefr.as_str().to_string(),
        entries,
        warnings,
    }
}

/// Pure merge rule when a Memrise entry matches an existing word (e.g., imported from PREP).
pub fn merge_memrise_into_existing(existing: &Word, incoming: &MemriseEntry) -> Word {
    let mut updated = existing.clone();
    if incoming.definition_en.is_some() {
        updated.definition_en = incoming.definition_en.clone();
    }
    if incoming.audio_url.is_some() {
        updated.audio_url = incoming.audio_url.clone();
    }
    updated.memrise = Some(incoming.meta.clone());

    if updated.cefr_source != Some(CefrSource::Manual) {
        updated.cefr = Some(incoming.cefr.as_str().to_string());
        updated.cefr_source = Some(CefrSource::Memrise);
    }

    if incoming.meta.learned == Some(true) && updated.status == WordStatus::Queued {
        updated.status = WordStatus::Known;
    }

    updated
}

pub fn build_new_memrise_word(incoming: &MemriseEntry) -> Word {
    let now = Utc::now();
    Word {
        id: None,
        word: incoming.word.clone(),
        word_key: incoming.word_key.clone(),
        lemma: None,
        ipa: None,
        meaning_vi: String::new(),
        meaning_vi_ai: None,
        definition_en: incoming.definition_en.clone(),
        pos: None,
        examples: Vec::new(),
        collocations: Vec::new(),
        fit_patterns: Vec::new(),
        cefr: Some(incoming.cefr.as_str().to_string()),
        cefr_source: Some(CefrSource::Memrise),
        tracks: Vec::new(),
        topics: Vec::new(),
        audio_url: incoming.audio_url.clone(),
        source: WordSource::Memrise,
        source_ref: Some(incoming.meta.learnable_id.clone()),
        source_order: None,
        memrise: Some(incoming.meta.clone()),
        status: incoming.status,
        labeled: false,
        enriched: false,
        enrich_attempts: 0,
        created_at: now,
        updated_at: now,
    }
}

pub async fn import_memrise_loaded(
    db: Option<&Database>,
    loaded: &LoadDirResult,
    dry_run: bool,
) -> Result<MemriseImportReport, MemriseError> {
    let mut report = MemriseImportReport {
        levels: Vec::new(),
        skipped_files: loaded.skipped_files.clone(),
    };

    for level in loaded.levels.values() {
        let mut lvl_report = LevelImportReport {
            cefr: level.cefr.clone(),
            total_entries: level.entries.len(),
            known: level
                .entries
                .iter()
                .filter(|e| e.status == WordStatus::Known)
                .count(),
            skipped_stopwords: level
                .entries
                .iter()
                .filter(|e| e.status == WordStatus::Skip)
                .count(),
            warnings: level.warnings.clone(),
            ..Default::default()
        };

        if dry_run {
            lvl_report.inserted = level.entries.len();
            report.levels.push(lvl_report);
            continue;
        }

        let db = db.expect("database required when dry_run is false");
        let coll = words_collection(db);

        for entry in &level.entries {
            if let Some(existing) = coll.find_one(doc! { "word_key": &entry.word_key }).await? {
                let merged = merge_memrise_into_existing(&existing, entry);
                let mut set_doc = doc! {
                    "memrise": bson::to_bson(&merged.memrise)?,
                    "updated_at": bson::to_bson(&Utc::now())?,
                };
                if let Some(def) = &merged.definition_en {
                    set_doc.insert("definition_en", def);
                }
                if let Some(audio) = &merged.audio_url {
                    set_doc.insert("audio_url", audio);
                }
                if existing.cefr_source != Some(CefrSource::Manual) {
                    set_doc.insert("cefr", entry.cefr.as_str());
                    set_doc.insert("cefr_source", "memrise");
                }
                if merged.status != existing.status {
                    set_doc.insert("status", merged.status.as_str());
                }

                coll.update_one(
                    doc! { "word_key": &entry.word_key },
                    doc! { "$set": set_doc },
                )
                .await?;
                lvl_report.merged += 1;
            } else {
                let new_word = build_new_memrise_word(entry);
                coll.insert_one(new_word).await?;
                lvl_report.inserted += 1;
            }
        }

        report.levels.push(lvl_report);
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_case_insensitive_memrise_filenames() {
        assert_eq!(match_memrise_filename("a1-01.json"), Some(Cefr::A1));
        assert_eq!(match_memrise_filename("A1-09.JSON"), Some(Cefr::A1));
        assert_eq!(match_memrise_filename("b2-12.json"), Some(Cefr::B2));
        assert_eq!(match_memrise_filename("notes.json"), None);
        assert_eq!(match_memrise_filename("a1-1.json"), None);
    }

    #[test]
    fn parses_dedupes_and_checks_completeness_across_two_pages() {
        let p1: MemrisePage = serde_json::from_str(
            r#"{
                "learnables": [
                    {
                        "learnableId": "1",
                        "learningElement": "about",
                        "definitionElement": "on the subject of",
                        "audioUrl": "https://static.memrise.com/1.mp3",
                        "progress": { "growthLevel": 9, "fullyGrown": true, "learned": true, "lastAnsweredAt": "2026-11-09T16:04:29.000Z" }
                    },
                    {
                        "learnableId": "2",
                        "learningElement": "invoice",
                        "definitionElement": "a bill",
                        "audioUrl": "https://static.memrise.com/2.mp3",
                        "progress": { "growthLevel": 6, "fullyGrown": true, "learned": true }
                    }
                ],
                "hasMorePages": true,
                "counts": { "total": 4, "learned": 2, "markedKnown": 0 }
            }"#,
        )
        .unwrap();

        let p2: MemrisePage = serde_json::from_str(
            r#"{
                "learnables": [
                    {
                        "learnableId": "2",
                        "learningElement": "invoice",
                        "definitionElement": "a bill",
                        "audioUrl": "https://static.memrise.com/2.mp3",
                        "progress": null
                    },
                    {
                        "learnableId": "3",
                        "learningElement": "ticket",
                        "definitionElement": "a pass for travel",
                        "audioUrl": "https://static.memrise.com/3.mp3",
                        "progress": null
                    }
                ],
                "hasMorePages": false,
                "counts": { "total": 4, "learned": 2, "markedKnown": 0 }
            }"#,
        )
        .unwrap();

        let res = parse_memrise_pages(
            Cefr::A1,
            &[
                ("a1-01.json".to_string(), p1),
                ("a1-02.json".to_string(), p2),
            ],
            None,
        );

        assert_eq!(res.entries.len(), 3);
        assert_eq!(res.entries[0].word_key, "about");
        assert_eq!(res.entries[0].status, WordStatus::Skip); // stopword wins
        assert_eq!(res.entries[1].word_key, "invoice");
        assert_eq!(res.entries[1].status, WordStatus::Known);
        assert_eq!(res.entries[2].word_key, "ticket");
        assert_eq!(res.entries[2].status, WordStatus::Queued);
        assert_eq!(res.warnings.len(), 1);
        assert!(res.warnings[0].contains("3/4"));
    }

    #[test]
    fn merges_into_existing_prep_word_without_overwriting_manual_cefr_or_meaning() {
        let now = Utc::now();
        let existing_prep = Word {
            id: None,
            word: "invoice".to_string(),
            word_key: "invoice".to_string(),
            lemma: None,
            ipa: Some("/ˈɪnvɔɪs/".to_string()),
            meaning_vi: "hóa đơn".to_string(),
            meaning_vi_ai: None,
            definition_en: None,
            pos: None,
            examples: vec![],
            collocations: vec![],
            fit_patterns: vec![],
            cefr: Some("B1".to_string()),
            cefr_source: Some(CefrSource::Ai),
            tracks: vec![],
            topics: vec![],
            audio_url: None,
            source: WordSource::Prepedu,
            source_ref: None,
            source_order: Some(12),
            memrise: None,
            status: WordStatus::Queued,
            labeled: true,
            enriched: false,
            enrich_attempts: 0,
            created_at: now,
            updated_at: now,
        };

        let incoming = MemriseEntry {
            word: "invoice".to_string(),
            word_key: "invoice".to_string(),
            definition_en: Some("a bill for goods".to_string()),
            audio_url: Some("https://static.memrise.com/invoice.mp3".to_string()),
            cefr: Cefr::A2,
            status: WordStatus::Known,
            meta: MemriseMeta {
                learnable_id: "99".to_string(),
                file: "a2-01.json".to_string(),
                growth_level: Some(8),
                fully_grown: Some(true),
                learned: Some(true),
                last_answered_at: None,
            },
        };

        let merged = merge_memrise_into_existing(&existing_prep, &incoming);
        assert_eq!(merged.source, WordSource::Prepedu);
        assert_eq!(merged.meaning_vi, "hóa đơn");
        assert_eq!(merged.ipa.as_deref(), Some("/ˈɪnvɔɪs/"));
        assert_eq!(merged.definition_en.as_deref(), Some("a bill for goods"));
        assert_eq!(
            merged.audio_url.as_deref(),
            Some("https://static.memrise.com/invoice.mp3")
        );
        assert_eq!(merged.cefr.as_deref(), Some("A2"));
        assert_eq!(merged.cefr_source, Some(CefrSource::Memrise));
        assert_eq!(merged.status, WordStatus::Known);

        // Manual CEFR must never be overwritten by Memrise.
        let mut manual_word = existing_prep.clone();
        manual_word.cefr_source = Some(CefrSource::Manual);
        let merged_manual = merge_memrise_into_existing(&manual_word, &incoming);
        assert_eq!(merged_manual.cefr.as_deref(), Some("B1"));
        assert_eq!(merged_manual.cefr_source, Some(CefrSource::Manual));
    }

    #[test]
    fn warns_when_metadata_missing_and_last_page_has_100_or_below_expected_total() {
        let make_learnable = |i: usize| MemriseLearnable {
            learnable_id: format!("id-{i}"),
            learning_element: format!("word{i}"),
            definition_element: None,
            audio_url: None,
            progress: None,
        };

        // Case (a): no counts/hasMorePages, last page has exactly 100 learnables -> warn.
        let full_page = MemrisePage {
            learnables: (0..100).map(make_learnable).collect(),
            has_more_pages: None,
            counts: None,
        };
        let res_full =
            parse_memrise_pages(Cefr::A1, &[("a1-01.json".to_string(), full_page)], None);
        assert_eq!(res_full.entries.len(), 100);
        assert_eq!(res_full.warnings.len(), 1);
        assert!(res_full.warnings[0].contains("100 từ"));

        // Case (b): no counts/hasMorePages, last page has < 100 learnables, --expected-total 200 -> warn shortfall.
        let partial_page = MemrisePage {
            learnables: (0..94).map(make_learnable).collect(),
            has_more_pages: None,
            counts: None,
        };
        let res_short = parse_memrise_pages(
            Cefr::A1,
            &[("a1-08.json".to_string(), partial_page)],
            Some(200),
        );
        assert_eq!(res_short.entries.len(), 94);
        assert_eq!(res_short.warnings.len(), 1);
        assert!(res_short.warnings[0].contains("94/200"));
        assert!(res_short.warnings[0].contains("thiếu 106 từ"));

        // Case (c): no counts/hasMorePages, < 100 learnables, no expected_total -> no warning.
        let ok_page = MemrisePage {
            learnables: (0..42).map(make_learnable).collect(),
            has_more_pages: None,
            counts: None,
        };
        let res_ok = parse_memrise_pages(Cefr::A1, &[("a1-09.json".to_string(), ok_page)], None);
        assert!(res_ok.warnings.is_empty());
    }
}
