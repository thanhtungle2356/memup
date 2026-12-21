use crate::config::AppConfig;
use crate::models::{
    AppSettings, DailyBatch, DailyStats, Intent, Mistake, Pattern, PatternProgress, Progress,
    Sentence, Session, Word,
};
use bson::doc;
use mongodb::{options::IndexOptions, Client, Collection, Database, IndexModel};
use std::time::Duration;
use thiserror::Error;
use tracing::info;

pub const COLL_WORDS: &str = "words";
pub const COLL_PATTERNS: &str = "patterns";
pub const COLL_INTENTS: &str = "intents";
pub const COLL_SENTENCES: &str = "sentences";
pub const COLL_PATTERN_PROGRESS: &str = "pattern_progress";
pub const COLL_MISTAKES: &str = "mistakes";
pub const COLL_DAILY_BATCHES: &str = "daily_batches";
pub const COLL_SETTINGS: &str = "settings";
pub const COLL_PROGRESS: &str = "progress";
pub const COLL_DAILY_STATS: &str = "daily_stats";
pub const COLL_SESSIONS: &str = "sessions";

#[derive(Debug, Error)]
pub enum DbError {
    #[error("mongodb error: {0}")]
    Mongo(#[from] mongodb::error::Error),
}

pub async fn connect(cfg: &AppConfig) -> Result<Database, DbError> {
    let client = Client::with_uri_str(&cfg.mongodb_uri).await?;
    let db = client.database(&cfg.mongodb_db);
    // Ping to verify connectivity early.
    db.run_command(doc! { "ping": 1 }).await?;
    Ok(db)
}

pub fn words_collection(db: &Database) -> Collection<Word> {
    db.collection(COLL_WORDS)
}

pub fn patterns_collection(db: &Database) -> Collection<Pattern> {
    db.collection(COLL_PATTERNS)
}

pub fn intents_collection(db: &Database) -> Collection<Intent> {
    db.collection(COLL_INTENTS)
}

pub fn sentences_collection(db: &Database) -> Collection<Sentence> {
    db.collection(COLL_SENTENCES)
}

pub fn pattern_progress_collection(db: &Database) -> Collection<PatternProgress> {
    db.collection(COLL_PATTERN_PROGRESS)
}

pub fn mistakes_collection(db: &Database) -> Collection<Mistake> {
    db.collection(COLL_MISTAKES)
}

pub fn daily_batches_collection(db: &Database) -> Collection<DailyBatch> {
    db.collection(COLL_DAILY_BATCHES)
}

pub fn settings_collection(db: &Database) -> Collection<AppSettings> {
    db.collection(COLL_SETTINGS)
}

pub fn progress_collection(db: &Database) -> Collection<Progress> {
    db.collection(COLL_PROGRESS)
}

pub fn daily_stats_collection(db: &Database) -> Collection<DailyStats> {
    db.collection(COLL_DAILY_STATS)
}

pub fn sessions_collection(db: &Database) -> Collection<Session> {
    db.collection(COLL_SESSIONS)
}

/// Build the full list of index definitions for `words`.
pub fn word_index_models() -> Vec<IndexModel> {
    vec![
        IndexModel::builder()
            .keys(doc! { "word_key": 1 })
            .options(IndexOptions::builder().unique(true).build())
            .build(),
        IndexModel::builder()
            .keys(doc! { "status": 1, "cefr": 1 })
            .build(),
        IndexModel::builder().keys(doc! { "tracks": 1 }).build(),
        IndexModel::builder().keys(doc! { "topics": 1 }).build(),
        IndexModel::builder().keys(doc! { "source_ref": 1 }).build(),
        IndexModel::builder().keys(doc! { "lemma": 1 }).build(),
    ]
}

pub fn pattern_index_models() -> Vec<IndexModel> {
    vec![IndexModel::builder()
        .keys(doc! { "code": 1 })
        .options(IndexOptions::builder().unique(true).build())
        .build()]
}

pub fn intent_index_models() -> Vec<IndexModel> {
    vec![IndexModel::builder()
        .keys(doc! { "code": 1 })
        .options(IndexOptions::builder().unique(true).build())
        .build()]
}

pub fn sentence_index_models() -> Vec<IndexModel> {
    vec![
        IndexModel::builder()
            .keys(doc! { "en_key": 1 })
            .options(IndexOptions::builder().unique(true).build())
            .build(),
        IndexModel::builder()
            .keys(doc! { "pattern_code": 1, "target_word_id": 1 })
            .build(),
        IndexModel::builder().keys(doc! { "intent": 1 }).build(),
    ]
}

pub fn pattern_progress_index_models() -> Vec<IndexModel> {
    vec![
        IndexModel::builder()
            .keys(doc! { "pattern_code": 1 })
            .options(IndexOptions::builder().unique(true).build())
            .build(),
        IndexModel::builder().keys(doc! { "due_at": 1 }).build(),
    ]
}

pub fn mistake_index_models() -> Vec<IndexModel> {
    vec![
        IndexModel::builder()
            .keys(doc! { "resolved_at": 1, "created_at": 1 })
            .build(),
        IndexModel::builder()
            .keys(doc! { "pattern_code": 1, "word_id": 1 })
            .build(),
    ]
}

pub fn daily_batch_index_models() -> Vec<IndexModel> {
    vec![IndexModel::builder()
        .keys(doc! { "date": 1 })
        .options(IndexOptions::builder().unique(true).build())
        .build()]
}

pub fn progress_index_models() -> Vec<IndexModel> {
    vec![
        IndexModel::builder()
            .keys(doc! { "word_id": 1 })
            .options(IndexOptions::builder().unique(true).build())
            .build(),
        IndexModel::builder().keys(doc! { "due_at": 1 }).build(),
    ]
}

pub fn daily_stats_index_models() -> Vec<IndexModel> {
    vec![IndexModel::builder()
        .keys(doc! { "date": 1 })
        .options(IndexOptions::builder().unique(true).build())
        .build()]
}

pub fn session_index_models() -> Vec<IndexModel> {
    vec![
        IndexModel::builder()
            .keys(doc! { "token_hash": 1 })
            .options(IndexOptions::builder().unique(true).build())
            .build(),
        IndexModel::builder()
            .keys(doc! { "expires_at": 1 })
            .options(
                IndexOptions::builder()
                    .expire_after(Duration::from_secs(0))
                    .build(),
            )
            .build(),
        IndexModel::builder()
            .keys(doc! { "email": 1, "created_at": -1 })
            .build(),
    ]
}

/// Create all required indexes idempotently. Safe to call on every startup.
pub async fn ensure_indexes(db: &Database) -> Result<(), DbError> {
    words_collection(db)
        .create_indexes(word_index_models())
        .await?;
    patterns_collection(db)
        .create_indexes(pattern_index_models())
        .await?;
    intents_collection(db)
        .create_indexes(intent_index_models())
        .await?;
    sentences_collection(db)
        .create_indexes(sentence_index_models())
        .await?;
    pattern_progress_collection(db)
        .create_indexes(pattern_progress_index_models())
        .await?;
    mistakes_collection(db)
        .create_indexes(mistake_index_models())
        .await?;
    daily_batches_collection(db)
        .create_indexes(daily_batch_index_models())
        .await?;
    progress_collection(db)
        .create_indexes(progress_index_models())
        .await?;
    daily_stats_collection(db)
        .create_indexes(daily_stats_index_models())
        .await?;
    sessions_collection(db)
        .create_indexes(session_index_models())
        .await?;
    info!("indexes ensured");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_indexes_match_spec() {
        let indexes = word_index_models();
        assert_eq!(indexes.len(), 6);
        assert_eq!(indexes[0].keys, doc! { "word_key": 1 });
        assert_eq!(
            indexes[0].options.as_ref().and_then(|o| o.unique),
            Some(true)
        );
        assert_eq!(indexes[1].keys, doc! { "status": 1, "cefr": 1 });
        assert_eq!(indexes[2].keys, doc! { "tracks": 1 });
        assert_eq!(indexes[3].keys, doc! { "topics": 1 });
        assert_eq!(indexes[4].keys, doc! { "source_ref": 1 });
        assert_eq!(indexes[5].keys, doc! { "lemma": 1 });
    }

    #[test]
    fn pattern_and_daily_batch_indexes_are_unique() {
        let p = pattern_index_models();
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].keys, doc! { "code": 1 });
        assert_eq!(p[0].options.as_ref().and_then(|o| o.unique), Some(true));

        let d = daily_batch_index_models();
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].keys, doc! { "date": 1 });
        assert_eq!(d[0].options.as_ref().and_then(|o| o.unique), Some(true));
    }

    #[test]
    fn progress_and_daily_stats_indexes_match_spec() {
        let p = progress_index_models();
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].keys, doc! { "word_id": 1 });
        assert_eq!(p[0].options.as_ref().and_then(|o| o.unique), Some(true));
        assert_eq!(p[1].keys, doc! { "due_at": 1 });

        let s = daily_stats_index_models();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].keys, doc! { "date": 1 });
        assert_eq!(s[0].options.as_ref().and_then(|o| o.unique), Some(true));
    }

    #[test]
    fn sprint3_indexes_match_spec() {
        let intents = intent_index_models();
        assert_eq!(intents.len(), 1);
        assert_eq!(intents[0].keys, doc! { "code": 1 });
        assert_eq!(
            intents[0].options.as_ref().and_then(|o| o.unique),
            Some(true)
        );

        let sentences = sentence_index_models();
        assert_eq!(sentences.len(), 3);
        assert_eq!(sentences[0].keys, doc! { "en_key": 1 });
        assert_eq!(
            sentences[0].options.as_ref().and_then(|o| o.unique),
            Some(true)
        );
        assert_eq!(
            sentences[1].keys,
            doc! { "pattern_code": 1, "target_word_id": 1 }
        );
        assert_eq!(sentences[2].keys, doc! { "intent": 1 });

        let pp = pattern_progress_index_models();
        assert_eq!(pp.len(), 2);
        assert_eq!(pp[0].keys, doc! { "pattern_code": 1 });
        assert_eq!(pp[0].options.as_ref().and_then(|o| o.unique), Some(true));
        assert_eq!(pp[1].keys, doc! { "due_at": 1 });

        let m = mistake_index_models();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].keys, doc! { "resolved_at": 1, "created_at": 1 });
        assert_eq!(m[1].keys, doc! { "pattern_code": 1, "word_id": 1 });
    }

    #[test]
    fn session_indexes_include_unique_token_hash_and_ttl() {
        let s = session_index_models();
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].keys, doc! { "token_hash": 1 });
        assert_eq!(s[0].options.as_ref().and_then(|o| o.unique), Some(true));
        assert_eq!(s[1].keys, doc! { "expires_at": 1 });
        assert_eq!(
            s[1].options.as_ref().and_then(|o| o.expire_after),
            Some(Duration::from_secs(0))
        );
        assert_eq!(s[2].keys, doc! { "email": 1, "created_at": -1 });
    }
}
