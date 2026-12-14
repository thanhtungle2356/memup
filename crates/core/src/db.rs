use crate::config::AppConfig;
use crate::models::{AppSettings, DailyBatch, DailyStats, Pattern, Progress, Word};
use bson::doc;
use mongodb::{options::IndexOptions, Client, Collection, Database, IndexModel};
use thiserror::Error;
use tracing::info;

pub const COLL_WORDS: &str = "words";
pub const COLL_PATTERNS: &str = "patterns";
pub const COLL_DAILY_BATCHES: &str = "daily_batches";
pub const COLL_SETTINGS: &str = "settings";
pub const COLL_PROGRESS: &str = "progress";
pub const COLL_DAILY_STATS: &str = "daily_stats";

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

/// Create all required indexes idempotently. Safe to call on every startup.
pub async fn ensure_indexes(db: &Database) -> Result<(), DbError> {
    words_collection(db)
        .create_indexes(word_index_models())
        .await?;
    patterns_collection(db)
        .create_indexes(pattern_index_models())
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
}
