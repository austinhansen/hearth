//! Who is asking: sessions, passwords, and the `Viewer` every handler receives.

use std::collections::BTreeSet;
use std::sync::Arc;

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderMap, header};
use serde::Serialize;
use sqlx::{AssertSqlSafe, SqlitePool};

use crate::db::{self, DbResult};
use crate::permissions::{self, Access};
use crate::web::AppState;

pub const COOKIE: &str = "hearth_session";
const MAX_AGE_SECS: i64 = 60 * 60 * 24 * 30;
/// The group every user belongs to without being added.
pub const EVERYONE: &str = "everyone";

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct User {
    pub id: String,
    pub name: String,
    pub email: Option<String>,
    pub home_board_id: Option<String>,
}

/// The person making a request, with every permission they hold (already expanded).
#[derive(Clone, Debug, Default)]
pub struct Viewer {
    pub user: Option<User>,
    pub groups: Vec<String>,
    pub perms: BTreeSet<String>,
}

impl Viewer {
    pub fn signed_in(&self) -> bool {
        self.user.is_some()
    }
    pub fn has(&self, p: &str) -> bool {
        self.perms.contains(p)
    }
    pub fn is_admin(&self) -> bool {
        self.has("admin")
    }
    pub fn id(&self) -> Option<&str> {
        self.user.as_ref().map(|u| u.id.as_str())
    }
    pub fn name(&self) -> &str {
        self.user.as_ref().map_or("", |u| u.name.as_str())
    }
}

impl FromRequestParts<Arc<AppState>> for Viewer {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        st: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        if let Some(v) = parts.extensions.get::<Viewer>() {
            return Ok(v.clone());
        }
        let v = load_viewer(&st.pool, &parts.headers)
            .await
            .unwrap_or_default();
        parts.extensions.insert(v.clone());
        Ok(v)
    }
}

pub async fn load_viewer(pool: &SqlitePool, headers: &HeaderMap) -> DbResult<Viewer> {
    // Scripts and the command line: `Authorization: Bearer <API token>`.
    if let Some(token) = bearer_token(headers) {
        return match crate::tokens::user_for(pool, &token).await? {
            Some(user) => viewer_for(pool, user).await,
            None => Ok(Viewer::default()),
        };
    }
    let Some(token) = cookie_token(headers) else {
        return Ok(Viewer::default());
    };
    let user: Option<User> = sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.home_board_id FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.token = ? AND s.created_at > ?",
    )
    .bind(token)
    .bind(db::now() - MAX_AGE_SECS)
    .fetch_optional(pool)
    .await?;
    let Some(user) = user else {
        return Ok(Viewer::default());
    };
    viewer_for(pool, user).await
}

pub async fn viewer_for(pool: &SqlitePool, user: User) -> DbResult<Viewer> {
    let mut groups: Vec<String> =
        sqlx::query_scalar("SELECT group_id FROM group_members WHERE user_id = ?")
            .bind(&user.id)
            .fetch_all(pool)
            .await?;
    groups.push(EVERYONE.to_string());
    let sql = format!(
        "SELECT permission FROM group_permissions WHERE group_id IN ({})",
        vec!["?"; groups.len()].join(",")
    );
    // Only `?` placeholders are added; the group ids themselves are bound.
    let mut q = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql));
    for g in &groups {
        q = q.bind(g);
    }
    let granted = q.fetch_all(pool).await?;
    let perms = permissions::expand(granted.iter().map(String::as_str));
    Ok(Viewer {
        user: Some(user),
        groups,
        perms,
    })
}

// --- access to boards and integrations -----------------------------------------------------

/// The best of the explicit grants a viewer holds on a board or integration.
async fn explicit_access(
    pool: &SqlitePool,
    table: &'static str,
    column: &'static str,
    id: &str,
    v: &Viewer,
) -> DbResult<Option<Access>> {
    let Some(uid) = v.id() else { return Ok(None) };
    let sql = format!(
        "SELECT permission FROM {table} WHERE {column} = ? AND (user_id = ? OR group_id IN ({}))",
        vec!["?"; v.groups.len()].join(",")
    );
    // `table` and `column` are compile-time constants; every value is bound.
    let mut q = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql))
        .bind(id)
        .bind(uid);
    for g in &v.groups {
        q = q.bind(g);
    }
    Ok(q.fetch_all(pool)
        .await?
        .iter()
        .filter_map(|p| Access::parse(p))
        .max())
}

pub async fn board_access(
    pool: &SqlitePool,
    v: &Viewer,
    board_id: &str,
    is_public: bool,
    creator: Option<&str>,
) -> DbResult<Option<Access>> {
    let global = if v.has("board-full-all") {
        Some(Access::Full)
    } else if v.has("board-modify-all") {
        Some(Access::Modify)
    } else if v.has("board-view-all") {
        Some(Access::View)
    } else {
        None
    };
    let own = (creator.is_some() && creator == v.id()).then_some(Access::Full);
    let public = is_public.then_some(Access::View);
    let explicit = explicit_access(pool, "board_permissions", "board_id", board_id, v).await?;
    Ok([global, own, public, explicit].into_iter().flatten().max())
}

pub async fn integration_access(
    pool: &SqlitePool,
    v: &Viewer,
    integration_id: &str,
) -> DbResult<Option<Access>> {
    let global = if v.has("integration-full-all") {
        Some(Access::Full)
    } else if v.has("integration-interact-all") {
        Some(Access::Modify)
    } else if v.has("integration-use-all") {
        Some(Access::View)
    } else {
        None
    };
    let explicit = explicit_access(
        pool,
        "integration_permissions",
        "integration_id",
        integration_id,
        v,
    )
    .await?;
    Ok(global.max(explicit))
}

// --- passwords and sessions ----------------------------------------------------------------

pub fn hash_password(password: &str) -> String {
    Argon2::default()
        .hash_password(password.as_bytes())
        .expect("hashing cannot fail")
        .to_string()
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| {
        Argon2::default()
            .verify_password(password.as_bytes(), &h)
            .is_ok()
    })
}

/// Checked against when a name doesn't exist, so a wrong name takes as long as a wrong password.
pub static DUMMY_HASH: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| hash_password("not a real password"));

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

pub fn bearer_token(headers: &HeaderMap) -> Option<String> {
    // `X-Api-Key`, as Sonarr and friends take it, works too.
    if let Some(k) = headers.get("x-api-key").and_then(|v| v.to_str().ok()) {
        return Some(k.trim().to_string());
    }
    let v = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = v.trim().split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim().to_string())
}

pub async fn create_session(pool: &SqlitePool, user_id: &str) -> DbResult<String> {
    let token = db::random_hex(32);
    sqlx::query("DELETE FROM sessions WHERE created_at <= ?")
        .bind(db::now() - MAX_AGE_SECS)
        .execute(pool)
        .await?;
    sqlx::query("INSERT INTO sessions (token, user_id, created_at) VALUES (?, ?, ?)")
        .bind(&token)
        .bind(user_id)
        .bind(db::now())
        .execute(pool)
        .await?;
    Ok(token)
}

pub async fn end_session(pool: &SqlitePool, headers: &HeaderMap) {
    if let Some(token) = cookie_token(headers) {
        let _ = sqlx::query("DELETE FROM sessions WHERE token = ?")
            .bind(token)
            .execute(pool)
            .await;
    }
}

pub fn set_cookie(token: &str) -> String {
    format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={MAX_AGE_SECS}")
}

pub fn clear_cookie() -> String {
    format!("{COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_verify() {
        let h = hash_password("correct horse");
        assert!(verify_password("correct horse", &h));
        assert!(!verify_password("wrong", &h));
        assert!(!verify_password("x", "not a hash"));
    }
}
