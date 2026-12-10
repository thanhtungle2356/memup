use crate::error::ApiError;
use axum::{
    extract::{Request, State},
    http::header,
    middleware::Next,
    response::Response,
};
use base64::Engine;
use subtle::ConstantTimeEq;

#[derive(Debug, Clone)]
pub struct BasicAuthConfig {
    pub user: String,
    pub password: String,
}

impl BasicAuthConfig {
    pub fn verify_header(&self, header_value: Option<&str>) -> bool {
        let Some(raw) = header_value else {
            return false;
        };
        let Some(encoded) = raw
            .strip_prefix("Basic ")
            .or_else(|| raw.strip_prefix("basic "))
        else {
            return false;
        };
        let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(encoded.trim()) else {
            return false;
        };
        let Ok(pair) = String::from_utf8(decoded) else {
            return false;
        };
        let Some((user, pass)) = pair.split_once(':') else {
            return false;
        };

        let user_ok = constant_time_str_eq(user, &self.user);
        let pass_ok = constant_time_str_eq(pass, &self.password);
        user_ok && pass_ok
    }
}

fn constant_time_str_eq(a: &str, b: &str) -> bool {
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

pub async fn basic_auth_middleware(
    State(auth): State<BasicAuthConfig>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let header_val = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());

    if auth.verify_header(header_val) {
        Ok(next.run(req).await)
    } else {
        Err(ApiError::Unauthorized(
            "invalid or missing credentials".to_string(),
        ))
    }
}
