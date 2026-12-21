use crate::error::ApiError;
use async_trait::async_trait;
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use bson::{doc, oid::ObjectId};
use chrono::{DateTime, Utc};
use futures::TryStreamExt;
use memup_core::{
    config::{normalize_email, AppConfig},
    db::sessions_collection,
    models::Session,
};
use mongodb::{options::FindOptions, Database};
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use thiserror::Error;

pub const OAUTH_COOKIE_NAME: &str = "memup_oauth";
pub const SESSION_COOKIE_NAME: &str = "memup_session";
pub const CSRF_HEADER_NAME: &str = "x-requested-with";
pub const CSRF_HEADER_VALUE: &str = "memup";
pub const OAUTH_COOKIE_MAX_AGE_SECS: i64 = 600;
pub const AUTH_RATE_LIMIT_MAX_REQUESTS: usize = 15;
pub const AUTH_RATE_LIMIT_WINDOW_SECS: u64 = 60;

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub google_client_id: String,
    pub google_client_secret: String,
    pub app_base_url: String,
    pub allowed_emails: Vec<String>,
    pub session_ttl_days: u32,
}

impl AuthConfig {
    pub fn from_app_config(cfg: &AppConfig) -> Self {
        Self {
            google_client_id: cfg.google_client_id.clone(),
            google_client_secret: cfg.google_client_secret.clone(),
            app_base_url: cfg.app_base_url.trim_end_matches('/').to_string(),
            allowed_emails: cfg.allowed_emails.clone(),
            session_ttl_days: cfg.session_ttl_days,
        }
    }

    pub fn redirect_uri(&self) -> String {
        format!(
            "{}/auth/google/callback",
            self.app_base_url.trim_end_matches('/')
        )
    }

    pub fn is_secure(&self) -> bool {
        is_https_url(&self.app_base_url)
    }

    pub fn session_ttl_secs(&self) -> i64 {
        i64::from(self.session_ttl_days) * 86_400
    }

    pub fn is_email_allowed(&self, email: &str) -> bool {
        let normalized = normalize_email(email);
        self.allowed_emails.iter().any(|e| e == &normalized)
    }
}

/// Generate a 32-byte cryptographically random token encoded as base64url (no padding).
pub fn generate_random_token() -> String {
    let mut buf = [0u8; 32];
    rand::rng().fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

/// Compute lowercase hex SHA-256 digest of `input`.
pub fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Compute PKCE S256 code challenge per RFC 7636: BASE64URL-ENCODE(SHA256(ASCII(code_verifier))).
pub fn pkce_s256_challenge(code_verifier: &str) -> String {
    let digest = Sha256::digest(code_verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub fn constant_time_str_eq(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    let len_eq = (a_bytes.len() as u64).ct_eq(&(b_bytes.len() as u64));
    if a_bytes.len() != b_bytes.len() {
        // Still run a dummy constant-time compare against self to avoid short-circuiting.
        let _ = a_bytes.ct_eq(a_bytes);
        return false;
    }
    bool::from(len_eq & a_bytes.ct_eq(b_bytes))
}

pub fn is_https_url(url: &str) -> bool {
    url.trim().to_ascii_lowercase().starts_with("https://")
}

/// Extract `scheme://host[:port]` origin from a base URL string.
pub fn extract_origin(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let (scheme, rest) = trimmed.split_once("://")?;
    let scheme_lower = scheme.to_ascii_lowercase();
    if scheme_lower != "http" && scheme_lower != "https" {
        return None;
    }
    let authority = rest.split('/').next()?;
    if authority.is_empty() || authority.contains(char::is_whitespace) {
        return None;
    }
    Some(format!("{scheme_lower}://{authority}"))
}

pub fn encode_oauth_cookie_value(state: &str, code_verifier: &str) -> String {
    format!("{state}.{code_verifier}")
}

pub fn decode_oauth_cookie_value(raw: &str) -> Option<(String, String)> {
    let (state, verifier) = raw.split_once('.')?;
    if state.is_empty() || verifier.is_empty() || verifier.contains('.') {
        return None;
    }
    Some((state.to_string(), verifier.to_string()))
}

pub fn build_oauth_cookie(state: &str, code_verifier: &str, secure: bool) -> String {
    let value = encode_oauth_cookie_value(state, code_verifier);
    let secure_attr = if secure { "; Secure" } else { "" };
    format!(
        "{OAUTH_COOKIE_NAME}={value}; HttpOnly; SameSite=Lax; Path=/auth/google/callback; Max-Age={OAUTH_COOKIE_MAX_AGE_SECS}{secure_attr}"
    )
}

pub fn build_clear_oauth_cookie(secure: bool) -> String {
    let secure_attr = if secure { "; Secure" } else { "" };
    format!(
        "{OAUTH_COOKIE_NAME}=; HttpOnly; SameSite=Lax; Path=/auth/google/callback; Max-Age=0{secure_attr}"
    )
}

pub fn build_session_cookie(raw_token: &str, ttl_secs: i64, secure: bool) -> String {
    let secure_attr = if secure { "; Secure" } else { "" };
    format!(
        "{SESSION_COOKIE_NAME}={raw_token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={ttl_secs}{secure_attr}"
    )
}

pub fn build_clear_session_cookie(secure: bool) -> String {
    let secure_attr = if secure { "; Secure" } else { "" };
    format!("{SESSION_COOKIE_NAME}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0{secure_attr}")
}

/// Extract a named cookie value from an HTTP `Cookie` header.
pub fn extract_cookie(cookie_header: Option<&str>, name: &str) -> Option<String> {
    let raw = cookie_header?;
    for pair in raw.split(';') {
        let Some((k, v)) = pair.trim().split_once('=') else {
            continue;
        };
        if k.trim() == name {
            let val = v.trim();
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

/// Verify CSRF protections for state-changing requests (`POST`, `PUT`, `PATCH`, `DELETE`):
/// - Requires `X-Requested-With: memup`.
/// - If `Origin` header is present, it must exactly match the origin of `APP_BASE_URL`.
pub fn verify_csrf_headers(
    x_requested_with: Option<&str>,
    origin: Option<&str>,
    app_base_url: &str,
) -> bool {
    let header_ok = x_requested_with.map(str::trim) == Some(CSRF_HEADER_VALUE);
    if !header_ok {
        return false;
    }
    if let Some(orig) = origin.map(str::trim).filter(|s| !s.is_empty()) {
        let Some(expected) = extract_origin(app_base_url) else {
            return false;
        };
        if orig != expected {
            return false;
        }
    }
    true
}

fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let is_unreserved =
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if is_unreserved {
            out.push(byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

pub fn build_google_auth_url(
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> String {
    let params = [
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("scope", "openid email profile"),
        ("code_challenge", code_challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("prompt", "select_account"),
    ];
    let query = params
        .iter()
        .map(|(k, v)| format!("{k}={}", url_encode_component(v)))
        .collect::<Vec<_>>()
        .join("&");
    format!("https://accounts.google.com/o/oauth2/v2/auth?{query}")
}

/// Extract client IP from `X-Forwarded-For` (first hop) with fallback to peer socket address.
pub fn extract_client_ip(headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    if let Some(xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        if let Some(first) = xff
            .split(',')
            .next()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return first.to_string();
        }
    }
    peer.map(|addr| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

#[derive(Debug, Clone)]
pub struct IpRateLimiter {
    max_requests: usize,
    window: Duration,
    buckets: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
}

impl IpRateLimiter {
    pub fn new(max_requests: usize, window: Duration) -> Self {
        Self {
            max_requests,
            window,
            buckets: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn default_auth() -> Self {
        Self::new(
            AUTH_RATE_LIMIT_MAX_REQUESTS,
            Duration::from_secs(AUTH_RATE_LIMIT_WINDOW_SECS),
        )
    }

    pub fn check(&self, ip: &str) -> bool {
        self.check_at(ip, Instant::now())
    }

    pub fn check_at(&self, ip: &str, now: Instant) -> bool {
        let mut guard = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        let entry = guard.entry(ip.to_string()).or_default();
        while let Some(&front) = entry.front() {
            if now.saturating_duration_since(front) >= self.window {
                entry.pop_front();
            } else {
                break;
            }
        }
        if entry.len() >= self.max_requests {
            return false;
        }
        entry.push_back(now);
        true
    }
}

#[async_trait]
pub trait SessionStore: Send + Sync {
    async fn create_session(&self, session: Session) -> Result<Session, ApiError>;
    async fn find_active_by_token_hash(
        &self,
        token_hash: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<Session>, ApiError>;
    async fn touch_last_seen(&self, id: ObjectId, now: DateTime<Utc>) -> Result<(), ApiError>;
    async fn list_active(&self, now: DateTime<Utc>) -> Result<Vec<Session>, ApiError>;
    async fn delete_by_token_hash(&self, token_hash: &str) -> Result<bool, ApiError>;
    async fn delete_by_id(&self, id: ObjectId) -> Result<bool, ApiError>;
    async fn delete_others(&self, keep_id: ObjectId) -> Result<u64, ApiError>;
}

pub struct MongoSessionStore {
    db: Database,
}

impl MongoSessionStore {
    pub fn new(db: Database) -> Self {
        Self { db }
    }
}

#[async_trait]
impl SessionStore for MongoSessionStore {
    async fn create_session(&self, mut session: Session) -> Result<Session, ApiError> {
        let id = session.id.unwrap_or_default();
        session.id = Some(id);
        sessions_collection(&self.db)
            .insert_one(&session)
            .await
            .map_err(|e| ApiError::Internal(format!("insert session: {e}")))?;
        Ok(session)
    }

    async fn find_active_by_token_hash(
        &self,
        token_hash: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<Session>, ApiError> {
        let now_bson = bson::DateTime::from_chrono(now);
        sessions_collection(&self.db)
            .find_one(doc! {
                "token_hash": token_hash,
                "expires_at": { "$gt": now_bson },
            })
            .await
            .map_err(|e| ApiError::Internal(format!("find session: {e}")))
    }

    async fn touch_last_seen(&self, id: ObjectId, now: DateTime<Utc>) -> Result<(), ApiError> {
        let now_bson = bson::DateTime::from_chrono(now);
        sessions_collection(&self.db)
            .update_one(
                doc! { "_id": id },
                doc! { "$set": { "last_seen_at": now_bson } },
            )
            .await
            .map_err(|e| ApiError::Internal(format!("touch session: {e}")))?;
        Ok(())
    }

    async fn list_active(&self, now: DateTime<Utc>) -> Result<Vec<Session>, ApiError> {
        let now_bson = bson::DateTime::from_chrono(now);
        let opts = FindOptions::builder()
            .sort(doc! { "created_at": -1 })
            .build();
        let cursor = sessions_collection(&self.db)
            .find(doc! { "expires_at": { "$gt": now_bson } })
            .with_options(opts)
            .await
            .map_err(|e| ApiError::Internal(format!("list sessions: {e}")))?;
        cursor
            .try_collect()
            .await
            .map_err(|e| ApiError::Internal(format!("collect sessions: {e}")))
    }

    async fn delete_by_token_hash(&self, token_hash: &str) -> Result<bool, ApiError> {
        let res = sessions_collection(&self.db)
            .delete_one(doc! { "token_hash": token_hash })
            .await
            .map_err(|e| ApiError::Internal(format!("delete session by token: {e}")))?;
        Ok(res.deleted_count > 0)
    }

    async fn delete_by_id(&self, id: ObjectId) -> Result<bool, ApiError> {
        let res = sessions_collection(&self.db)
            .delete_one(doc! { "_id": id })
            .await
            .map_err(|e| ApiError::Internal(format!("delete session by id: {e}")))?;
        Ok(res.deleted_count > 0)
    }

    async fn delete_others(&self, keep_id: ObjectId) -> Result<u64, ApiError> {
        let res = sessions_collection(&self.db)
            .delete_many(doc! { "_id": { "$ne": keep_id } })
            .await
            .map_err(|e| ApiError::Internal(format!("delete other sessions: {e}")))?;
        Ok(res.deleted_count)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleUserInfo {
    pub email: String,
    pub email_verified: bool,
    pub name: Option<String>,
}

#[derive(Debug, Error)]
pub enum OAuthError {
    #[error("token exchange failed: {0}")]
    TokenExchange(String),
    #[error("userinfo fetch failed: {0}")]
    UserInfo(String),
}

#[async_trait]
pub trait GoogleOAuthClient: Send + Sync {
    async fn exchange_code(
        &self,
        code: &str,
        code_verifier: &str,
        redirect_uri: &str,
    ) -> Result<String, OAuthError>;

    async fn fetch_userinfo(&self, access_token: &str) -> Result<GoogleUserInfo, OAuthError>;
}

pub struct HttpGoogleOAuthClient {
    http: reqwest::Client,
    client_id: String,
    client_secret: String,
}

impl HttpGoogleOAuthClient {
    pub fn new(client_id: String, client_secret: String) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .expect("build reqwest client");
        Self {
            http,
            client_id,
            client_secret,
        }
    }
}

#[derive(Debug, Deserialize)]
struct GoogleTokenResponse {
    access_token: String,
}

#[derive(Debug, Deserialize)]
struct GoogleUserInfoResponse {
    email: String,
    #[serde(default)]
    email_verified: bool,
    #[serde(default)]
    name: Option<String>,
}

#[async_trait]
impl GoogleOAuthClient for HttpGoogleOAuthClient {
    async fn exchange_code(
        &self,
        code: &str,
        code_verifier: &str,
        redirect_uri: &str,
    ) -> Result<String, OAuthError> {
        let form = [
            ("code", code),
            ("client_id", self.client_id.as_str()),
            ("client_secret", self.client_secret.as_str()),
            ("redirect_uri", redirect_uri),
            ("grant_type", "authorization_code"),
            ("code_verifier", code_verifier),
        ];

        let resp = self
            .http
            .post("https://oauth2.googleapis.com/token")
            .form(&form)
            .send()
            .await
            .map_err(|e| OAuthError::TokenExchange(e.to_string()))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(OAuthError::TokenExchange(format!("HTTP {status}: {body}")));
        }

        let token: GoogleTokenResponse = resp
            .json()
            .await
            .map_err(|e| OAuthError::TokenExchange(e.to_string()))?;

        if token.access_token.trim().is_empty() {
            return Err(OAuthError::TokenExchange(
                "empty access_token in response".to_string(),
            ));
        }
        Ok(token.access_token)
    }

    async fn fetch_userinfo(&self, access_token: &str) -> Result<GoogleUserInfo, OAuthError> {
        let resp = self
            .http
            .get("https://openidconnect.googleapis.com/v1/userinfo")
            .bearer_auth(access_token)
            .send()
            .await
            .map_err(|e| OAuthError::UserInfo(e.to_string()))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            return Err(OAuthError::UserInfo(format!("HTTP {status}: {body}")));
        }

        let info: GoogleUserInfoResponse = resp
            .json()
            .await
            .map_err(|e| OAuthError::UserInfo(e.to_string()))?;

        Ok(GoogleUserInfo {
            email: info.email,
            email_verified: info.email_verified,
            name: info.name,
        })
    }
}

#[derive(Clone)]
pub struct AuthState {
    pub config: AuthConfig,
    pub sessions: Arc<dyn SessionStore>,
    pub oauth: Arc<dyn GoogleOAuthClient>,
    pub rate_limiter: IpRateLimiter,
}

#[derive(Debug, Clone)]
pub struct CurrentSession {
    pub id: ObjectId,
    pub token_hash: String,
    pub email: String,
    pub name: String,
}

pub const LAST_SEEN_TOUCH_INTERVAL_SECS: i64 = 300;

pub async fn session_auth_middleware(
    State(auth): State<AuthState>,
    mut req: Request,
    next: Next,
) -> Response {
    let cookie_header = req
        .headers()
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok());

    if let Some(raw_token) = extract_cookie(cookie_header, SESSION_COOKIE_NAME) {
        let token_hash = sha256_hex(&raw_token);
        let now = Utc::now();
        match auth
            .sessions
            .find_active_by_token_hash(&token_hash, now)
            .await
        {
            Ok(Some(session)) => {
                if let Some(id) = session.id {
                    if (now - session.last_seen_at).num_seconds() >= LAST_SEEN_TOUCH_INTERVAL_SECS {
                        if let Err(err) = auth.sessions.touch_last_seen(id, now).await {
                            tracing::warn!(?err, "failed to update session last_seen_at");
                        }
                    }
                    req.extensions_mut().insert(CurrentSession {
                        id,
                        token_hash: session.token_hash,
                        email: session.email,
                        name: session.name,
                    });
                    return next.run(req).await;
                }
            }
            Ok(None) => {}
            Err(err) => {
                tracing::error!(?err, "session lookup failed");
                if req.uri().path().starts_with("/api/") {
                    return err.into_response();
                }
            }
        }
    }

    if req.uri().path().starts_with("/api/") {
        ApiError::Unauthorized("authentication required".to_string()).into_response()
    } else {
        (StatusCode::FOUND, [(header::LOCATION, "/login.html")]).into_response()
    }
}

pub async fn csrf_middleware(
    State(auth): State<AuthState>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        let xrw = req
            .headers()
            .get(CSRF_HEADER_NAME)
            .and_then(|v| v.to_str().ok());
        let origin = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok());
        if !verify_csrf_headers(xrw, origin, &auth.config.app_base_url) {
            return Err(ApiError::Forbidden("CSRF validation failed".to_string()));
        }
    }
    Ok(next.run(req).await)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_challenge_matches_rfc_7636_test_vector() {
        // RFC 7636 Appendix B
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let expected = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
        assert_eq!(pkce_s256_challenge(verifier), expected);
    }

    #[test]
    fn token_generation_and_sha256_hash_differ_and_are_unique() {
        let t1 = generate_random_token();
        let t2 = generate_random_token();
        assert_ne!(t1, t2);
        assert_eq!(t1.len(), 43); // 32 bytes base64url without padding

        let h1 = sha256_hex(&t1);
        assert_ne!(h1, t1);
        assert_eq!(h1.len(), 64);
        assert_eq!(h1, sha256_hex(&t1));
    }

    #[test]
    fn cookies_toggle_secure_attribute_by_https() {
        let oauth_https = build_oauth_cookie("state123", "verifier456", true);
        assert!(oauth_https.contains("memup_oauth=state123.verifier456"));
        assert!(oauth_https.contains("HttpOnly"));
        assert!(oauth_https.contains("SameSite=Lax"));
        assert!(oauth_https.contains("Path=/auth/google/callback"));
        assert!(oauth_https.contains("Max-Age=600"));
        assert!(oauth_https.contains("; Secure"));

        let oauth_http = build_oauth_cookie("state123", "verifier456", false);
        assert!(!oauth_http.contains("Secure"));

        let sess_https = build_session_cookie("rawtok", 86400, true);
        assert!(sess_https.contains("memup_session=rawtok"));
        assert!(sess_https.contains("Path=/; Max-Age=86400; Secure"));

        let sess_http = build_session_cookie("rawtok", 86400, false);
        assert!(!sess_http.contains("Secure"));

        assert_eq!(
            decode_oauth_cookie_value("state123.verifier456"),
            Some(("state123".to_string(), "verifier456".to_string()))
        );
        assert_eq!(decode_oauth_cookie_value("malformed"), None);
    }

    #[test]
    fn extract_cookie_finds_target_among_multiple_cookies() {
        let header = "other=1; memup_session=abc_123; foo=bar";
        assert_eq!(
            extract_cookie(Some(header), SESSION_COOKIE_NAME),
            Some("abc_123".to_string())
        );
        assert_eq!(extract_cookie(Some(header), "missing"), None);
        assert_eq!(extract_cookie(None, SESSION_COOKIE_NAME), None);
    }

    #[test]
    fn csrf_verification_requires_header_and_matching_origin_when_present() {
        let base = "https://memup.onrender.com";
        assert!(verify_csrf_headers(Some("memup"), None, base));
        assert!(verify_csrf_headers(
            Some("memup"),
            Some("https://memup.onrender.com"),
            base
        ));
        // Missing or wrong X-Requested-With -> rejected
        assert!(!verify_csrf_headers(
            None,
            Some("https://memup.onrender.com"),
            base
        ));
        assert!(!verify_csrf_headers(
            Some("other"),
            Some("https://memup.onrender.com"),
            base
        ));
        // Wrong Origin -> rejected even with X-Requested-With
        assert!(!verify_csrf_headers(
            Some("memup"),
            Some("https://evil.example.com"),
            base
        ));
        assert!(!verify_csrf_headers(
            Some("memup"),
            Some("http://memup.onrender.com"),
            base
        ));
    }

    #[test]
    fn ip_rate_limiter_blocks_16th_request_and_releases_after_window() {
        let limiter = IpRateLimiter::new(15, Duration::from_secs(60));
        let start = Instant::now();

        for i in 0..15 {
            assert!(
                limiter.check_at("203.0.113.10", start + Duration::from_secs(i)),
                "request {} should be allowed",
                i + 1
            );
        }
        assert!(
            !limiter.check_at("203.0.113.10", start + Duration::from_secs(30)),
            "16th request within 60s should be blocked"
        );
        // Another IP is unaffected
        assert!(limiter.check_at("198.51.100.5", start + Duration::from_secs(30)));

        // After 60s from the first request, one slot opens up
        assert!(limiter.check_at("203.0.113.10", start + Duration::from_secs(60)));
    }
}
