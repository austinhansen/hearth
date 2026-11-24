//! Users and groups.

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::auth::{self, EVERYONE, User};
use crate::db::{self, DbResult, clip};
use crate::permissions;

pub async fn user_count(pool: &SqlitePool) -> DbResult<i64> {
    sqlx::query_scalar("SELECT COUNT(*) FROM users")
        .fetch_one(pool)
        .await
}

pub async fn users(pool: &SqlitePool) -> DbResult<Vec<User>> {
    sqlx::query_as("SELECT id, name, email, home_board_id FROM users ORDER BY name COLLATE NOCASE")
        .fetch_all(pool)
        .await
}

pub async fn user(pool: &SqlitePool, id: &str) -> DbResult<Option<User>> {
    sqlx::query_as("SELECT id, name, email, home_board_id FROM users WHERE id = ?")
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// The user and password hash for a login attempt.
pub async fn for_login(pool: &SqlitePool, name: &str) -> DbResult<Option<(User, String)>> {
    let row: Option<(String, String, Option<String>, Option<String>, String)> = sqlx::query_as(
        "SELECT id, name, email, home_board_id, password_hash FROM users WHERE name = ?",
    )
    .bind(name.trim())
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(id, name, email, home_board_id, hash)| {
        (
            User {
                id,
                name,
                email,
                home_board_id,
            },
            hash,
        )
    }))
}

pub fn valid_username(name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.len() < 2 || n.len() > 40 {
        return Err("Usernames are 2 to 40 characters.".into());
    }
    if !n.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c)) {
        return Err("Use letters, numbers, dots, dashes and underscores in usernames.".into());
    }
    Ok(n.to_string())
}

pub fn valid_password(p: &str) -> Result<(), String> {
    if p.chars().count() < 8 {
        return Err("Passwords need at least 8 characters.".into());
    }
    if p.len() > 256 {
        return Err("That password is too long.".into());
    }
    Ok(())
}

pub async fn create_user(
    pool: &SqlitePool,
    name: &str,
    email: Option<&str>,
    password: &str,
) -> DbResult<String> {
    let id = db::new_id();
    sqlx::query(
        "INSERT INTO users (id, name, email, password_hash, created_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(name)
    .bind(email.filter(|e| !e.is_empty()))
    .bind(auth::hash_password(password))
    .bind(db::now())
    .execute(pool)
    .await?;
    Ok(id)
}

pub async fn update_user(
    pool: &SqlitePool,
    id: &str,
    name: &str,
    email: Option<&str>,
) -> DbResult<()> {
    sqlx::query("UPDATE users SET name = ?, email = ? WHERE id = ?")
        .bind(name)
        .bind(email.filter(|e| !e.is_empty()))
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn set_password(pool: &SqlitePool, id: &str, password: &str) -> DbResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE users SET password_hash = ? WHERE id = ?")
        .bind(auth::hash_password(password))
        .bind(id)
        .execute(&mut *tx)
        .await?;
    // Changing a password signs out every other session.
    sqlx::query("DELETE FROM sessions WHERE user_id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

pub async fn set_home_board(pool: &SqlitePool, id: &str, board: Option<&str>) -> DbResult<()> {
    sqlx::query("UPDATE users SET home_board_id = ? WHERE id = ?")
        .bind(board)
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn delete_user(pool: &SqlitePool, id: &str) -> DbResult<()> {
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

/// Users who are administrators through some group.
pub async fn admin_ids(pool: &SqlitePool) -> DbResult<Vec<String>> {
    sqlx::query_scalar(
        "SELECT DISTINCT gm.user_id FROM group_members gm
         JOIN group_permissions gp ON gp.group_id = gm.group_id WHERE gp.permission = 'admin'",
    )
    .fetch_all(pool)
    .await
}

// --- groups --------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    pub id: String,
    pub name: String,
    pub position: i64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupDetail {
    #[serde(flatten)]
    pub group: Group,
    pub members: Vec<String>,
    pub permissions: Vec<String>,
}

pub async fn groups(pool: &SqlitePool) -> DbResult<Vec<Group>> {
    sqlx::query_as("SELECT id, name, position FROM groups ORDER BY id = 'everyone', position, name COLLATE NOCASE")
        .fetch_all(pool)
        .await
}

pub async fn group(pool: &SqlitePool, id: &str) -> DbResult<Option<GroupDetail>> {
    let Some(group) =
        sqlx::query_as::<_, Group>("SELECT id, name, position FROM groups WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await?
    else {
        return Ok(None);
    };
    let members = sqlx::query_scalar("SELECT user_id FROM group_members WHERE group_id = ?")
        .bind(id)
        .fetch_all(pool)
        .await?;
    let permissions =
        sqlx::query_scalar("SELECT permission FROM group_permissions WHERE group_id = ?")
            .bind(id)
            .fetch_all(pool)
            .await?;
    Ok(Some(GroupDetail {
        group,
        members,
        permissions,
    }))
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct GroupInput {
    pub name: String,
    pub members: Vec<String>,
    pub permissions: Vec<String>,
}

impl GroupInput {
    pub fn validate(mut self) -> Result<Self, String> {
        self.name = clip(&self.name, 60);
        if self.name.is_empty() {
            return Err("Give the group a name.".into());
        }
        self.permissions.retain(|p| permissions::is_known(p));
        self.permissions.sort();
        self.permissions.dedup();
        self.members.sort();
        self.members.dedup();
        Ok(self)
    }
}

pub async fn save_group(pool: &SqlitePool, id: Option<&str>, g: &GroupInput) -> DbResult<String> {
    let id = id.map_or_else(db::new_id, str::to_string);
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO groups (id, name, position) VALUES (?, ?, (SELECT COALESCE(MAX(position), 0) + 1 FROM groups))
         ON CONFLICT (id) DO UPDATE SET name = excluded.name",
    )
    .bind(&id)
    .bind(&g.name)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM group_permissions WHERE group_id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    for p in &g.permissions {
        sqlx::query("INSERT INTO group_permissions (group_id, permission) VALUES (?, ?)")
            .bind(&id)
            .bind(p)
            .execute(&mut *tx)
            .await?;
    }
    // Everyone is everyone: that group has no explicit members.
    sqlx::query("DELETE FROM group_members WHERE group_id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    if id != EVERYONE {
        for u in &g.members {
            sqlx::query("INSERT OR IGNORE INTO group_members (group_id, user_id) SELECT ?, id FROM users WHERE id = ?")
                .bind(&id)
                .bind(u)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(id)
}

pub async fn delete_group(pool: &SqlitePool, id: &str) -> DbResult<()> {
    sqlx::query("DELETE FROM groups WHERE id = ? AND id <> ?")
        .bind(id)
        .bind(EVERYONE)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn add_member(pool: &SqlitePool, group: &str, user: &str) -> DbResult<()> {
    sqlx::query("INSERT OR IGNORE INTO group_members (group_id, user_id) VALUES (?, ?)")
        .bind(group)
        .bind(user)
        .execute(pool)
        .await
        .map(|_| ())
}

/// The built-in groups: "everyone" (every user) and "admins" (all permissions).
pub async fn ensure_builtin_groups(pool: &SqlitePool) -> DbResult<()> {
    sqlx::query("INSERT OR IGNORE INTO groups (id, name, position) VALUES (?, 'everyone', 0)")
        .bind(EVERYONE)
        .execute(pool)
        .await?;
    Ok(())
}

/// First run: create the admin user and an admins group holding the admin permission.
pub async fn create_first_admin(pool: &SqlitePool, name: &str, password: &str) -> DbResult<String> {
    let uid = create_user(pool, name, None, password).await?;
    let gid = save_group(
        pool,
        None,
        &GroupInput {
            name: "admins".into(),
            members: vec![uid.clone()],
            permissions: vec!["admin".into()],
        },
    )
    .await?;
    let _ = gid;
    Ok(uid)
}
