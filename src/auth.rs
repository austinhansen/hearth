//! Optional login. Without `HEARTH_PASSWORD` anyone who can reach Hearth can change the
//! board (fine on a trusted LAN). With it, changes need a login, and with `HEARTH_PRIVATE`
//! so does seeing the board.

use axum::http::HeaderMap;
use axum::http::header;
use sqlx::SqlitePool;

pub const COOKIE: &str = "hearth_session";
const MAX_AGE_SECS: i64 = 60 * 60 * 24 * 30;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

pub fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, _)| *k == COOKIE)
        .map(|(_, v)| v.to_string())
        .filter(|v| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit()))
}

pub async fn has_session(pool: &SqlitePool, headers: &HeaderMap) -> bool {
    let Some(token) = cookie_token(headers) else {
        return false;
    };
    sqlx::query_scalar::<_, i64>("SELECT 1 FROM sessions WHERE token = ? AND created_at > ?")
        .bind(token)
        .bind(now() - MAX_AGE_SECS)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten()
        .is_some()
}

pub async fn create_session(pool: &SqlitePool) -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("no randomness available: {e}"))?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    sqlx::query("DELETE FROM sessions WHERE created_at <= ?")
        .bind(now() - MAX_AGE_SECS)
        .execute(pool)
        .await
        .map_err(|e| e.to_string())?;
    sqlx::query("INSERT INTO sessions (token, created_at) VALUES (?, ?)")
        .bind(&token)
        .bind(now())
        .execute(pool)
        .await
        .map_err(|e| e.to_string())?;
    Ok(token)
}

pub async fn end_session(pool: &SqlitePool, headers: &HeaderMap) {
    if let Some(token) = cookie_token(headers) {
        let _ = sqlx::query("DELETE FROM sessions WHERE token = ?").bind(token).execute(pool).await;
    }
}

pub fn set_cookie(token: &str) -> String {
    format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={MAX_AGE_SECS}")
}

pub fn clear_cookie() -> String {
    format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
}

/// Constant-time comparison so response timing doesn't leak the password.
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = (a.len() ^ b.len()) as u8;
    for i in 0..a.len().max(b.len()) {
        diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
    }
    diff == 0
}
