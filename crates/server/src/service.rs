use crate::error::ApiError;
use async_trait::async_trait;
use bson::{doc, oid::ObjectId};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use futures::TryStreamExt;
use memup_core::{
    db::{patterns_collection, settings_collection, words_collection},
    importers::prepedu::normalize_ipa,
    llm::router::LlmRouter,
    models::{
        settings::APP_SETTINGS_ID, AppSettings, CefrSource, ExampleSentence, MemriseMeta, Pattern,
        Word, WordSource, WordStatus,
    },
    seed::patterns::default_patterns,
    services::{
        daily::get_or_create_today_batch,
        enrichment::{enrich_batch_manual, EnrichReport},
        generator::{
            accept_generated_words, generate_words, AcceptReport, GeneratedItem, GeneratorError,
        },
        labeling::label_batch,
    },
    taxonomy::{is_valid_topic, is_valid_track, normalize_word_key, Cefr},
};
use mongodb::{
    options::{FindOptions, ReplaceOptions},
    Database,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use tracing::warn;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordDto {
    pub id: String,
    pub word: String,
    pub word_key: String,
    pub lemma: Option<String>,
    pub ipa: Option<String>,
    pub meaning_vi: String,
    pub meaning_vi_ai: Option<String>,
    pub definition_en: Option<String>,
    pub pos: Option<String>,
    pub examples: Vec<ExampleSentence>,
    pub collocations: Vec<String>,
    pub fit_patterns: Vec<String>,
    pub cefr: Option<String>,
    pub cefr_source: Option<CefrSource>,
    pub tracks: Vec<String>,
    pub topics: Vec<String>,
    pub audio_url: Option<String>,
    pub source: WordSource,
    pub source_ref: Option<String>,
    pub source_order: Option<i64>,
    pub memrise: Option<MemriseMeta>,
    pub status: WordStatus,
    pub labeled: bool,
    pub enriched: bool,
    pub enrich_attempts: u32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<Word> for WordDto {
    fn from(w: Word) -> Self {
        Self {
            id: w.id.map(|id| id.to_hex()).unwrap_or_default(),
            word: w.word,
            word_key: w.word_key,
            lemma: w.lemma,
            ipa: w.ipa,
            meaning_vi: w.meaning_vi,
            meaning_vi_ai: w.meaning_vi_ai,
            definition_en: w.definition_en,
            pos: w.pos,
            examples: w.examples,
            collocations: w.collocations,
            fit_patterns: w.fit_patterns,
            cefr: w.cefr,
            cefr_source: w.cefr_source,
            tracks: w.tracks,
            topics: w.topics,
            audio_url: w.audio_url,
            source: w.source,
            source_ref: w.source_ref,
            source_order: w.source_order,
            memrise: w.memrise,
            status: w.status,
            labeled: w.labeled,
            enriched: w.enriched,
            enrich_attempts: w.enrich_attempts,
            created_at: w.created_at,
            updated_at: w.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodayWordsResponse {
    pub date: String,
    pub settings: SettingsPayload,
    pub words: Vec<WordDto>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ListWordsQuery {
    pub source: Option<String>,
    pub status: Option<String>,
    pub cefr: Option<String>,
    pub track: Option<String>,
    pub topic: Option<String>,
    pub labeled: Option<bool>,
    pub enriched: Option<bool>,
    pub q: Option<String>,
    pub page: Option<u64>,
    pub page_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListWordsResponse {
    pub items: Vec<WordDto>,
    pub total: u64,
    pub page: u64,
    pub page_size: u64,
    pub stats_by_cefr: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateWordRequest {
    pub word: String,
    pub meaning_vi: Option<String>,
    pub ipa: Option<String>,
    pub cefr: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PatchWordRequest {
    pub status: Option<String>,
    pub meaning_vi: Option<String>,
    pub ipa: Option<String>,
    pub examples: Option<Vec<ExampleSentence>>,
    pub cefr: Option<String>,
    pub tracks: Option<Vec<String>>,
    pub topics: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SettingsPayload {
    pub daily_new_words: u32,
    pub target_cefr: String,
    pub track: String,
    pub focus_topics: Vec<String>,
}

impl From<AppSettings> for SettingsPayload {
    fn from(s: AppSettings) -> Self {
        Self {
            daily_new_words: s.daily_new_words,
            target_cefr: s.target_cefr,
            track: s.track,
            focus_topics: s.focus_topics,
        }
    }
}

#[async_trait]
pub trait AppService: Send + Sync {
    async fn today_words(&self) -> Result<TodayWordsResponse, ApiError>;
    async fn list_words(&self, q: ListWordsQuery) -> Result<ListWordsResponse, ApiError>;
    async fn create_word(&self, req: CreateWordRequest) -> Result<WordDto, ApiError>;
    async fn patch_word(&self, id: &str, req: PatchWordRequest) -> Result<WordDto, ApiError>;
    async fn enrich_words(&self, ids: Vec<String>) -> Result<EnrichReport, ApiError>;
    async fn generate(
        &self,
        cefr: Cefr,
        track: String,
        topic: String,
        count: usize,
    ) -> Result<Vec<GeneratedItem>, ApiError>;
    async fn accept_generated(
        &self,
        items: Vec<GeneratedItem>,
        set_focus: bool,
    ) -> Result<AcceptReport, ApiError>;
    async fn list_patterns(&self) -> Result<Vec<Pattern>, ApiError>;
    async fn get_settings(&self) -> Result<SettingsPayload, ApiError>;
    async fn put_settings(&self, req: SettingsPayload) -> Result<SettingsPayload, ApiError>;
}

pub struct MongoAppService {
    db: Database,
    llm: Arc<LlmRouter>,
    tz: Tz,
    default_settings: AppSettings,
}

impl MongoAppService {
    pub fn new(db: Database, llm: Arc<LlmRouter>, tz: Tz, default_settings: AppSettings) -> Self {
        Self {
            db,
            llm,
            tz,
            default_settings,
        }
    }
}

#[async_trait]
impl AppService for MongoAppService {
    async fn today_words(&self) -> Result<TodayWordsResponse, ApiError> {
        let res = get_or_create_today_batch(&self.db, &self.llm, self.tz, &self.default_settings)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        Ok(TodayWordsResponse {
            date: res.date,
            settings: res.settings.into(),
            words: res.words.into_iter().map(WordDto::from).collect(),
        })
    }

    async fn list_words(&self, q: ListWordsQuery) -> Result<ListWordsResponse, ApiError> {
        let page = q.page.unwrap_or(1).max(1);
        let page_size = q.page_size.unwrap_or(50).clamp(1, 200);
        let skip = (page - 1) * page_size;

        let mut filter = doc! {};
        if let Some(src) = q.source.as_deref().filter(|s| !s.trim().is_empty()) {
            let parsed = WordSource::parse(src)
                .ok_or_else(|| ApiError::BadRequest(format!("invalid source '{src}'")))?;
            filter.insert("source", parsed.as_str());
        }
        if let Some(status) = q.status.as_deref().filter(|s| !s.trim().is_empty()) {
            let parsed = WordStatus::parse(status)
                .ok_or_else(|| ApiError::BadRequest(format!("invalid status '{status}'")))?;
            filter.insert("status", parsed.as_str());
        }
        if let Some(cefr) = q.cefr.as_deref().filter(|s| !s.trim().is_empty()) {
            let parsed = Cefr::parse(cefr)
                .ok_or_else(|| ApiError::BadRequest(format!("invalid cefr '{cefr}'")))?;
            filter.insert("cefr", parsed.as_str());
        }
        if let Some(track) = q.track.as_deref().filter(|s| !s.trim().is_empty()) {
            let t = track.trim().to_ascii_lowercase();
            if !is_valid_track(&t) {
                return Err(ApiError::BadRequest(format!("invalid track '{track}'")));
            }
            filter.insert("tracks", t);
        }
        if let Some(topic) = q.topic.as_deref().filter(|s| !s.trim().is_empty()) {
            let t = topic.trim().to_ascii_lowercase();
            if !is_valid_topic(&t) {
                return Err(ApiError::BadRequest(format!("invalid topic '{topic}'")));
            }
            filter.insert("topics", t);
        }
        if let Some(labeled) = q.labeled {
            filter.insert("labeled", labeled);
        }
        if let Some(enriched) = q.enriched {
            filter.insert("enriched", enriched);
        }
        if let Some(search) = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let escaped = regex_escape(search);
            filter.insert(
                "$or",
                vec![
                    doc! { "word": { "$regex": &escaped, "$options": "i" } },
                    doc! { "meaning_vi": { "$regex": &escaped, "$options": "i" } },
                    doc! { "definition_en": { "$regex": &escaped, "$options": "i" } },
                ],
            );
        }

        let coll = words_collection(&self.db);
        let total = coll
            .count_documents(filter.clone())
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        let opts = FindOptions::builder()
            .skip(skip)
            .limit(page_size as i64)
            .sort(doc! { "created_at": -1, "word_key": 1 })
            .build();
        let items: Vec<Word> = coll
            .find(filter)
            .with_options(opts)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        // Compute counts by CEFR across the collection for the stats bar.
        let mut stats_by_cefr = BTreeMap::new();
        for level in Cefr::ALL {
            let count = coll
                .count_documents(doc! { "cefr": level.as_str() })
                .await
                .unwrap_or(0);
            stats_by_cefr.insert(level.as_str().to_string(), count);
        }

        Ok(ListWordsResponse {
            items: items.into_iter().map(WordDto::from).collect(),
            total,
            page,
            page_size,
            stats_by_cefr,
        })
    }

    async fn create_word(&self, req: CreateWordRequest) -> Result<WordDto, ApiError> {
        let word = req.word.split_whitespace().collect::<Vec<_>>().join(" ");
        let word_key = normalize_word_key(&word);
        if word_key.is_empty() {
            return Err(ApiError::BadRequest("word must not be empty".to_string()));
        }

        let (cefr, cefr_source) = match req.cefr.as_deref().map(str::trim).filter(|s| !s.is_empty())
        {
            Some(raw) => {
                let parsed = Cefr::parse(raw)
                    .ok_or_else(|| ApiError::BadRequest(format!("invalid cefr '{raw}'")))?;
                (Some(parsed.as_str().to_string()), Some(CefrSource::Manual))
            }
            None => (None, None),
        };

        let ipa = req.ipa.as_deref().and_then(normalize_ipa);
        let meaning_vi = req.meaning_vi.unwrap_or_default().trim().to_string();

        let coll = words_collection(&self.db);
        if coll
            .find_one(doc! { "word_key": &word_key })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .is_some()
        {
            return Err(ApiError::Conflict(format!("word '{word}' already exists")));
        }

        let now = Utc::now();
        let new_word = Word {
            id: Some(ObjectId::new()),
            word,
            word_key: word_key.clone(),
            lemma: None,
            ipa,
            meaning_vi,
            meaning_vi_ai: None,
            definition_en: None,
            pos: None,
            examples: Vec::new(),
            collocations: Vec::new(),
            fit_patterns: Vec::new(),
            cefr,
            cefr_source,
            tracks: Vec::new(),
            topics: Vec::new(),
            audio_url: None,
            source: WordSource::Manual,
            source_ref: None,
            source_order: None,
            memrise: None,
            status: WordStatus::Queued,
            labeled: false,
            enriched: false,
            enrich_attempts: 0,
            created_at: now,
            updated_at: now,
        };

        coll.insert_one(&new_word)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        // Automatically label the single manually added word; swallow LLM errors so creation succeeds.
        if let Err(err) = label_batch(&self.db, &self.llm, std::slice::from_ref(&new_word)).await {
            warn!(error = %err, word = %new_word.word, "auto-labeling manual word failed");
        }

        let reloaded = coll
            .find_one(doc! { "word_key": &word_key })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .unwrap_or(new_word);

        Ok(WordDto::from(reloaded))
    }

    async fn patch_word(&self, id: &str, req: PatchWordRequest) -> Result<WordDto, ApiError> {
        let oid = ObjectId::parse_str(id)
            .map_err(|_| ApiError::BadRequest(format!("invalid word id '{id}'")))?;

        let mut set_doc = doc! {
            "updated_at": bson::to_bson(&Utc::now()).map_err(|e| ApiError::Internal(e.to_string()))?,
        };

        if let Some(status_raw) = req.status {
            let status = WordStatus::parse(&status_raw)
                .ok_or_else(|| ApiError::BadRequest(format!("invalid status '{status_raw}'")))?;
            set_doc.insert("status", status.as_str());
        }
        if let Some(meaning) = req.meaning_vi {
            set_doc.insert("meaning_vi", meaning.trim());
        }
        if let Some(ipa_raw) = req.ipa {
            let normalized = normalize_ipa(&ipa_raw);
            match normalized {
                Some(v) => {
                    set_doc.insert("ipa", v);
                }
                None => {
                    set_doc.insert("ipa", bson::Bson::Null);
                }
            }
        }
        if let Some(examples) = req.examples {
            let b = bson::to_bson(&examples).map_err(|e| ApiError::Internal(e.to_string()))?;
            set_doc.insert("examples", b);
        }
        if let Some(cefr_raw) = req.cefr {
            let cefr = Cefr::parse(&cefr_raw)
                .ok_or_else(|| ApiError::BadRequest(format!("invalid cefr '{cefr_raw}'")))?;
            set_doc.insert("cefr", cefr.as_str());
            set_doc.insert("cefr_source", "manual");
        }
        if let Some(tracks) = req.tracks {
            for t in &tracks {
                if !is_valid_track(t) {
                    return Err(ApiError::BadRequest(format!("invalid track '{t}'")));
                }
            }
            let normalized: Vec<String> = tracks
                .into_iter()
                .map(|t| t.trim().to_ascii_lowercase())
                .collect();
            set_doc.insert("tracks", normalized);
        }
        if let Some(topics) = req.topics {
            for t in &topics {
                if !is_valid_topic(t) {
                    return Err(ApiError::BadRequest(format!("invalid topic '{t}'")));
                }
            }
            let normalized: Vec<String> = topics
                .into_iter()
                .map(|t| t.trim().to_ascii_lowercase())
                .collect();
            set_doc.insert("topics", normalized);
        }

        let coll = words_collection(&self.db);
        let res = coll
            .update_one(doc! { "_id": oid }, doc! { "$set": set_doc })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;

        if res.matched_count == 0 {
            return Err(ApiError::NotFound(format!("word '{id}' not found")));
        }

        let updated = coll
            .find_one(doc! { "_id": oid })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .ok_or_else(|| ApiError::NotFound(format!("word '{id}' not found")))?;

        Ok(WordDto::from(updated))
    }

    async fn enrich_words(&self, ids: Vec<String>) -> Result<EnrichReport, ApiError> {
        let mut oids = Vec::with_capacity(ids.len());
        for raw in ids {
            let oid = ObjectId::parse_str(&raw)
                .map_err(|_| ApiError::BadRequest(format!("invalid word id '{raw}'")))?;
            oids.push(oid);
        }
        Ok(enrich_batch_manual(&self.db, &self.llm, &oids).await)
    }

    async fn generate(
        &self,
        cefr: Cefr,
        track: String,
        topic: String,
        count: usize,
    ) -> Result<Vec<GeneratedItem>, ApiError> {
        generate_words(&self.db, &self.llm, cefr, &track, &topic, count)
            .await
            .map_err(|e| match e {
                GeneratorError::InvalidInput(msg) => ApiError::BadRequest(msg),
                GeneratorError::Llm(err) => ApiError::LlmUnavailable(err.to_string()),
                other => ApiError::Internal(other.to_string()),
            })
    }

    async fn accept_generated(
        &self,
        items: Vec<GeneratedItem>,
        set_focus: bool,
    ) -> Result<AcceptReport, ApiError> {
        accept_generated_words(&self.db, &items, set_focus, &self.default_settings)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))
    }

    async fn list_patterns(&self) -> Result<Vec<Pattern>, ApiError> {
        let coll = patterns_collection(&self.db);
        let opts = FindOptions::builder().sort(doc! { "code": 1 }).build();
        let items: Vec<Pattern> = coll
            .find(doc! {})
            .with_options(opts)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        if items.is_empty() {
            Ok(default_patterns())
        } else {
            Ok(items)
        }
    }

    async fn get_settings(&self) -> Result<SettingsPayload, ApiError> {
        let s = settings_collection(&self.db)
            .find_one(doc! { "_id": APP_SETTINGS_ID })
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .unwrap_or_else(|| self.default_settings.clone());
        Ok(s.into())
    }

    async fn put_settings(&self, req: SettingsPayload) -> Result<SettingsPayload, ApiError> {
        let validated = validate_settings_payload(req)?;
        let doc_val = AppSettings {
            id: APP_SETTINGS_ID.to_string(),
            daily_new_words: validated.daily_new_words,
            target_cefr: validated.target_cefr.clone(),
            track: validated.track.clone(),
            focus_topics: validated.focus_topics.clone(),
            accent: memup_core::models::settings::default_accent(),
            audio_source: memup_core::models::settings::default_audio_source(),
            daily_review_cap: memup_core::models::settings::default_daily_review_cap(),
            session_chunk: memup_core::models::settings::default_session_chunk(),
        };
        let opts = ReplaceOptions::builder().upsert(true).build();
        settings_collection(&self.db)
            .replace_one(doc! { "_id": APP_SETTINGS_ID }, &doc_val)
            .with_options(opts)
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?;
        Ok(validated)
    }
}

pub fn validate_settings_payload(req: SettingsPayload) -> Result<SettingsPayload, ApiError> {
    if !(1..=30).contains(&req.daily_new_words) {
        return Err(ApiError::BadRequest(
            "daily_new_words must be between 1 and 30".to_string(),
        ));
    }
    let cefr = Cefr::parse(&req.target_cefr).ok_or_else(|| {
        ApiError::BadRequest(format!("invalid target_cefr '{}'", req.target_cefr))
    })?;
    let track = req.track.trim().to_ascii_lowercase();
    if !is_valid_track(&track) {
        return Err(ApiError::BadRequest(format!(
            "invalid track '{}'",
            req.track
        )));
    }
    let mut focus_topics = Vec::new();
    for topic in req.focus_topics {
        let t = topic.trim().to_ascii_lowercase();
        if !is_valid_topic(&t) {
            return Err(ApiError::BadRequest(format!("invalid topic '{topic}'")));
        }
        if !focus_topics.contains(&t) {
            focus_topics.push(t);
        }
    }

    Ok(SettingsPayload {
        daily_new_words: req.daily_new_words,
        target_cefr: cefr.as_str().to_string(),
        track,
        focus_topics,
    })
}

fn regex_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if matches!(
            c,
            '.' | '+' | '*' | '?' | '^' | '$' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '\\'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
