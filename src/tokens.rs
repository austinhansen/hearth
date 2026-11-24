//! API tokens for scripts and the `hearth` command line. A token acts as its user, with that
//! user's permissions, and goes in `Authorization: Bearer <token>`. Only a SHA-256 hash is
//! stored, so a token is shown once, when it's made.

use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::auth::User;
use crate::db::{self, DbResult};

/// Every token starts with this, so one is easy to recognise (and to find in a leaked file).
pub const PREFIX: &str = "hearth_";

#[derive(Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Token {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
}

fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn valid_name(name: &str) -> Result<String, String> {
    let name = db::clip(name, 60);
    if name.is_empty() {
        return Err("Give the token a name, such as what will use it.".into());
    }
    Ok(name)
}

/// Make a token for a user. Returns its id and the token itself (the only time it's seen).
pub async fn create(pool: &SqlitePool, user_id: &str, name: &str) -> DbResult<(String, String)> {
    let id = db::new_id();
    let token = format!("{PREFIX}{}", db::random_hex(24));
    sqlx::query(
        "INSERT INTO api_tokens (id, user_id, name, token_hash, created_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(user_id)
    .bind(name)
    .bind(hash(&token))
    .bind(db::now())
    .execute(pool)
    .await?;
    Ok((id, token))
}

pub async fn list(pool: &SqlitePool, user_id: &str) -> DbResult<Vec<Token>> {
    sqlx::query_as("SELECT id, name, created_at, last_used_at FROM api_tokens WHERE user_id = ? ORDER BY created_at")
        .bind(user_id)
        .fetch_all(pool)
        .await
}

/// Revoke one of a user's tokens. False if they have no such token.
pub async fn revoke(pool: &SqlitePool, user_id: &str, id: &str) -> DbResult<bool> {
    let r = sqlx::query("DELETE FROM api_tokens WHERE id = ? AND user_id = ?")
        .bind(id)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// The user a token belongs to, noting that it was used.
pub async fn user_for(pool: &SqlitePool, token: &str) -> DbResult<Option<User>> {
    if !token.starts_with(PREFIX) || token.len() > 100 {
        return Ok(None);
    }
    let h = hash(token);
    let user: Option<User> = sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.home_board_id FROM api_tokens t JOIN users u ON u.id = t.user_id
         WHERE t.token_hash = ?",
    )
    .bind(&h)
    .fetch_optional(pool)
    .await?;
    if user.is_some() {
        // Once a minute is plenty for "last used".
        sqlx::query("UPDATE api_tokens SET last_used_at = ?1 WHERE token_hash = ?2 AND coalesce(last_used_at, 0) < ?1 - 60")
            .bind(db::now())
            .bind(&h)
            .execute(pool)
            .await?;
    }
    Ok(user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_hash_stably() {
        assert_eq!(hash("hearth_abc"), hash("hearth_abc"));
        assert_ne!(hash("hearth_abc"), hash("hearth_abd"));
        assert_eq!(hash("x").len(), 64);
    }
}
