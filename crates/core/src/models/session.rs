use bson::oid::ObjectId;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    #[serde(rename = "_id", skip_serializing_if = "Option::is_none")]
    pub id: Option<ObjectId>,
    pub token_hash: String,
    pub email: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub user_agent: String,
    #[serde(default)]
    pub ip: String,
    #[serde(with = "bson::serde_helpers::chrono_datetime_as_bson_datetime")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "bson::serde_helpers::chrono_datetime_as_bson_datetime")]
    pub last_seen_at: DateTime<Utc>,
    #[serde(with = "bson::serde_helpers::chrono_datetime_as_bson_datetime")]
    pub expires_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use bson::Bson;

    #[test]
    fn session_serializes_timestamps_as_bson_datetime_for_ttl_index() {
        let now = Utc::now();
        let session = Session {
            id: None,
            token_hash: "abc123".to_string(),
            email: "me@gmail.com".to_string(),
            name: "Tung".to_string(),
            user_agent: "Mozilla/5.0".to_string(),
            ip: "127.0.0.1".to_string(),
            created_at: now,
            last_seen_at: now,
            expires_at: now + chrono::Duration::days(30),
        };

        let doc = bson::to_document(&session).expect("serialize session to BSON");
        assert!(matches!(doc.get("created_at"), Some(Bson::DateTime(_))));
        assert!(matches!(doc.get("last_seen_at"), Some(Bson::DateTime(_))));
        assert!(matches!(doc.get("expires_at"), Some(Bson::DateTime(_))));

        let roundtrip: Session = bson::from_document(doc).expect("deserialize session from BSON");
        assert_eq!(roundtrip.token_hash, session.token_hash);
        assert_eq!(roundtrip.email, session.email);
        assert_eq!(
            roundtrip.expires_at.timestamp_millis(),
            session.expires_at.timestamp_millis()
        );
    }
}
