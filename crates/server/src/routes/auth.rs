use crate::{
    auth::{
        build_clear_oauth_cookie, build_clear_session_cookie, build_google_auth_url,
        build_oauth_cookie, build_session_cookie, constant_time_str_eq, decode_oauth_cookie_value,
        extract_client_ip, extract_cookie, generate_random_token, pkce_s256_challenge, sha256_hex,
        AuthState, CurrentSession, OAUTH_COOKIE_NAME, SESSION_COOKIE_NAME,
    },
    error::ApiError,
};
use axum::{
    extract::{ConnectInfo, Extension, Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use bson::oid::ObjectId;
use chrono::{DateTime, Duration, Utc};
use memup_core::{config::normalize_email, models::Session};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use tracing::warn;

#[derive(Debug, Deserialize)]
pub struct GoogleCallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct MeResponse {
    pub email: String,
    pub name: String,
    pub session_id: String,
}

#[derive(Debug, Serialize)]
pub struct SessionItemDto {
    pub id: String,
    pub email: String,
    pub name: String,
    pub user_agent: String,
    pub ip: String,
    pub created_at: DateTime<Utc>,
    pub last_seen_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub is_current: bool,
}

#[derive(Debug, Serialize)]
pub struct SessionsListResponse {
    pub items: Vec<SessionItemDto>,
}

#[derive(Debug, Serialize)]
pub struct RevokeSessionResponse {
    pub deleted: bool,
    pub was_current: bool,
}

#[derive(Debug, Serialize)]
pub struct RevokeOthersResponse {
    pub revoked: u64,
}

fn redirect_with_cookies(location: &str, cookies: &[String]) -> Response {
    let mut resp = (
        StatusCode::FOUND,
        [(header::LOCATION, location.to_string())],
    )
        .into_response();
    for cookie in cookies {
        if let Ok(val) = HeaderValue::from_str(cookie) {
            resp.headers_mut().append(header::SET_COOKIE, val);
        }
    }
    resp
}

pub async fn google_login(
    State(auth): State<AuthState>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
) -> Response {
    let ip = extract_client_ip(&headers, peer.map(|Extension(ConnectInfo(addr))| addr));
    if !auth.rate_limiter.check(&ip) {
        return ApiError::TooManyRequests(
            "too many authentication requests; please try again in a minute".to_string(),
        )
        .into_response();
    }

    let state = generate_random_token();
    let code_verifier = generate_random_token();
    let code_challenge = pkce_s256_challenge(&code_verifier);
    let redirect_uri = auth.config.redirect_uri();
    let auth_url = build_google_auth_url(
        &auth.config.google_client_id,
        &redirect_uri,
        &state,
        &code_challenge,
    );
    let oauth_cookie = build_oauth_cookie(&state, &code_verifier, auth.config.is_secure());

    redirect_with_cookies(&auth_url, &[oauth_cookie])
}

pub async fn google_callback(
    State(auth): State<AuthState>,
    headers: HeaderMap,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    Query(query): Query<GoogleCallbackQuery>,
) -> Response {
    let ip = extract_client_ip(&headers, peer.map(|Extension(ConnectInfo(addr))| addr));
    if !auth.rate_limiter.check(&ip) {
        return ApiError::TooManyRequests(
            "too many authentication requests; please try again in a minute".to_string(),
        )
        .into_response();
    }

    let clear_oauth = build_clear_oauth_cookie(auth.config.is_secure());

    if query.error.is_some() {
        return redirect_with_cookies("/login.html?error=oauth_failed", &[clear_oauth]);
    }

    let (Some(code), Some(state)) = (query.code, query.state) else {
        return redirect_with_cookies("/login.html?error=invalid_state", &[clear_oauth]);
    };

    let cookie_header = headers.get(header::COOKIE).and_then(|v| v.to_str().ok());
    let Some(raw_oauth_cookie) = extract_cookie(cookie_header, OAUTH_COOKIE_NAME) else {
        return redirect_with_cookies("/login.html?error=invalid_state", &[clear_oauth]);
    };
    let Some((expected_state, code_verifier)) = decode_oauth_cookie_value(&raw_oauth_cookie) else {
        return redirect_with_cookies("/login.html?error=invalid_state", &[clear_oauth]);
    };

    if !constant_time_str_eq(&state, &expected_state) {
        return redirect_with_cookies("/login.html?error=invalid_state", &[clear_oauth]);
    }

    let redirect_uri = auth.config.redirect_uri();
    let access_token = match auth
        .oauth
        .exchange_code(&code, &code_verifier, &redirect_uri)
        .await
    {
        Ok(tok) => tok,
        Err(err) => {
            warn!(?err, "google oauth token exchange failed");
            return redirect_with_cookies("/login.html?error=oauth_failed", &[clear_oauth]);
        }
    };

    let userinfo = match auth.oauth.fetch_userinfo(&access_token).await {
        Ok(info) => info,
        Err(err) => {
            warn!(?err, "google oauth userinfo fetch failed");
            return redirect_with_cookies("/login.html?error=oauth_failed", &[clear_oauth]);
        }
    };

    if !userinfo.email_verified || !auth.config.is_email_allowed(&userinfo.email) {
        warn!(email = %userinfo.email, verified = userinfo.email_verified, "login denied");
        return redirect_with_cookies("/login.html?error=forbidden", &[clear_oauth]);
    }

    let raw_token = generate_random_token();
    let token_hash = sha256_hex(&raw_token);
    let now = Utc::now();
    let ttl_secs = auth.config.session_ttl_secs();
    let expires_at = now + Duration::seconds(ttl_secs);
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .chars()
        .take(512)
        .collect::<String>();

    let session = Session {
        id: None,
        token_hash,
        email: normalize_email(&userinfo.email),
        name: userinfo.name.unwrap_or_default(),
        user_agent,
        ip,
        created_at: now,
        last_seen_at: now,
        expires_at,
    };

    if let Err(err) = auth.sessions.create_session(session).await {
        warn!(?err, "failed to persist session");
        return redirect_with_cookies("/login.html?error=oauth_failed", &[clear_oauth]);
    }

    let session_cookie = build_session_cookie(&raw_token, ttl_secs, auth.config.is_secure());
    redirect_with_cookies("/", &[clear_oauth, session_cookie])
}

pub async fn logout(
    State(auth): State<AuthState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    let cookie_header = headers.get(header::COOKIE).and_then(|v| v.to_str().ok());
    if let Some(raw_token) = extract_cookie(cookie_header, SESSION_COOKIE_NAME) {
        let token_hash = sha256_hex(&raw_token);
        let _ = auth.sessions.delete_by_token_hash(&token_hash).await?;
    }

    let clear_cookie = build_clear_session_cookie(auth.config.is_secure());
    let mut resp = Json(serde_json::json!({ "ok": true })).into_response();
    if let Ok(val) = HeaderValue::from_str(&clear_cookie) {
        resp.headers_mut().append(header::SET_COOKIE, val);
    }
    Ok(resp)
}

pub async fn get_me(Extension(current): Extension<CurrentSession>) -> Json<MeResponse> {
    Json(MeResponse {
        email: current.email,
        name: current.name,
        session_id: current.id.to_hex(),
    })
}

pub async fn list_sessions(
    State(auth): State<AuthState>,
    Extension(current): Extension<CurrentSession>,
) -> Result<Json<SessionsListResponse>, ApiError> {
    let sessions = auth.sessions.list_active(Utc::now()).await?;
    let items = sessions
        .into_iter()
        .filter_map(|s| {
            let id = s.id?;
            Some(SessionItemDto {
                id: id.to_hex(),
                email: s.email,
                name: s.name,
                user_agent: s.user_agent,
                ip: s.ip,
                created_at: s.created_at,
                last_seen_at: s.last_seen_at,
                expires_at: s.expires_at,
                is_current: id == current.id,
            })
        })
        .collect();
    Ok(Json(SessionsListResponse { items }))
}

pub async fn delete_session(
    State(auth): State<AuthState>,
    Extension(current): Extension<CurrentSession>,
    Path(id_str): Path<String>,
) -> Result<Response, ApiError> {
    let oid = ObjectId::parse_str(&id_str)
        .map_err(|_| ApiError::BadRequest("invalid session id".to_string()))?;
    let deleted = auth.sessions.delete_by_id(oid).await?;
    if !deleted {
        return Err(ApiError::NotFound("session not found".to_string()));
    }
    let was_current = oid == current.id;
    let mut resp = Json(RevokeSessionResponse {
        deleted: true,
        was_current,
    })
    .into_response();
    if was_current {
        let clear_cookie = build_clear_session_cookie(auth.config.is_secure());
        if let Ok(val) = HeaderValue::from_str(&clear_cookie) {
            resp.headers_mut().append(header::SET_COOKIE, val);
        }
    }
    Ok(resp)
}

pub async fn revoke_other_sessions(
    State(auth): State<AuthState>,
    Extension(current): Extension<CurrentSession>,
) -> Result<Json<RevokeOthersResponse>, ApiError> {
    let revoked = auth.sessions.delete_others(current.id).await?;
    Ok(Json(RevokeOthersResponse { revoked }))
}
