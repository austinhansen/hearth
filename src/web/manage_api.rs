//! The Manage area's API: first run, profile, apps, integrations, search engines, users,
//! groups and server settings.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use super::{ApiError, ApiResult, Body, Shared, bad, forbidden, need, need_admin, not_found};
use crate::auth::{self, EVERYONE, Viewer};
use crate::boards::{self, Grant};
use crate::catalog::{self, AppInput, SearchEngineInput};
use crate::integrations::{self, Context, store};
use crate::people::{self, GroupInput};
use crate::permissions::Access;
use crate::{db, web};

#[derive(Serialize)]
pub struct Created {
    id: String,
}

// --- first run -----------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct InitInput {
    username: String,
    password: String,
}

/// Create the first administrator. Only works while there are no users.
pub async fn init(State(st): Shared, Body(i): Body<InitInput>) -> Result<Response, ApiError> {
    if people::user_count(&st.pool).await? > 0 {
        return Err(bad("Hearth is already set up. Log in instead."));
    }
    let name = people::valid_username(&i.username).map_err(bad)?;
    people::valid_password(&i.password).map_err(bad)?;
    let uid = people::create_first_admin(&st.pool, &name, &i.password).await?;
    // A first board, so there's somewhere to land.
    if boards::list(&st.pool).await?.is_empty() {
        let id = boards::create(&st.pool, "home", false, Some(&uid)).await?;
        db::set_setting(&st.pool, "homeBoardId", &id).await?;
    }
    let token = auth::create_session(&st.pool, &uid).await?;
    Ok((
        [(header::SET_COOKIE, auth::set_cookie(&token))],
        Json(Created { id: uid }),
    )
        .into_response())
}

// --- profile -------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInput {
    name: String,
    email: Option<String>,
    home_board_id: Option<String>,
}

pub async fn update_profile(
    State(st): Shared,
    viewer: Viewer,
    Body(p): Body<ProfileInput>,
) -> ApiResult<()> {
    let id = viewer.id().ok_or_else(forbidden)?;
    let name = people::valid_username(&p.name).map_err(bad)?;
    people::update_user(&st.pool, id, &name, p.email.as_deref().map(str::trim)).await?;
    people::set_home_board(
        &st.pool,
        id,
        p.home_board_id.as_deref().filter(|b| !b.is_empty()),
    )
    .await?;
    Ok(Json(()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordChange {
    current: String,
    new_password: String,
}

pub async fn change_own_password(
    State(st): Shared,
    viewer: Viewer,
    Body(p): Body<PasswordChange>,
) -> Result<Response, ApiError> {
    let user = viewer.user.as_ref().ok_or_else(forbidden)?;
    let (_, hash) = people::for_login(&st.pool, &user.name)
        .await?
        .ok_or_else(forbidden)?;
    if !auth::verify_password(&p.current, &hash) {
        return Err(bad("The current password isn't right."));
    }
    people::valid_password(&p.new_password).map_err(bad)?;
    people::set_password(&st.pool, &user.id, &p.new_password).await?;
    // That signed out every session, this one included; start a fresh one.
    let token = auth::create_session(&st.pool, &user.id).await?;
    Ok(([(header::SET_COOKIE, auth::set_cookie(&token))], Json(())).into_response())
}

// --- apps ----------------------------------------------------------------------------------

pub async fn create_app(
    State(st): Shared,
    viewer: Viewer,
    Body(a): Body<AppInput>,
) -> ApiResult<Created> {
    need(&viewer, "app-create")?;
    let a = a.validate().map_err(bad)?;
    let id = catalog::create_app(&st.pool, &a).await?;
    st.status.wake.notify_one();
    Ok(Json(Created { id }))
}

pub async fn update_app(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(a): Body<AppInput>,
) -> ApiResult<()> {
    need(&viewer, "app-modify-all")?;
    let a = a.validate().map_err(bad)?;
    if !catalog::update_app(&st.pool, &id, &a).await? {
        return Err(not_found("app"));
    }
    st.status.wake.notify_one();
    Ok(Json(()))
}

pub async fn delete_app(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<()> {
    need(&viewer, "app-full-all")?;
    let app = web::edit_api::find_app(&st, &id).await?;
    catalog::delete_app(&st.pool, &app.id).await?;
    Ok(Json(()))
}

// --- integrations --------------------------------------------------------------------------

async fn need_integration(
    st: &web::AppState,
    v: &Viewer,
    id: &str,
    level: Access,
) -> Result<(), ApiError> {
    match auth::integration_access(&st.pool, v, id).await? {
        Some(a) if a >= level => Ok(()),
        _ => Err(forbidden()),
    }
}

pub async fn get_integration(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<store::IntegrationForm> {
    let id = web::edit_api::integration_id(&st, &viewer, &id).await?;
    need_integration(&st, &viewer, &id, Access::Full).await?;
    Ok(Json(
        store::form(&st.pool, &st.secrets, &id)
            .await?
            .ok_or_else(|| not_found("integration"))?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewIntegration {
    #[serde(flatten)]
    input: store::IntegrationInput,
    /// An app's id or name, instead of `appId`.
    #[serde(default)]
    app: Option<String>,
    /// Check the connection first, and save nothing if it fails.
    #[serde(default)]
    test: bool,
}

pub async fn create_integration(
    State(st): Shared,
    viewer: Viewer,
    Body(n): Body<NewIntegration>,
) -> ApiResult<Created> {
    need(&viewer, "integration-create")?;
    let mut i = n.input;
    if n.app.is_some() {
        i.app_id = web::edit_api::app_id(&st, n.app.as_deref()).await?;
    }
    let i = i.validate(&[]).map_err(bad)?;
    if n.test {
        web::edit_api::failed_test(try_connect(&st, &i, i.secrets.clone()).await)?;
    }
    let id = store::create(&st.pool, &st.secrets, &i).await?;
    // The creator gets full access to what they made.
    if let Some(uid) = viewer.id() {
        if !viewer.has("integration-full-all") {
            sqlx::query("INSERT OR IGNORE INTO integration_permissions (integration_id, user_id, permission) VALUES (?, ?, 'full')")
                .bind(&id)
                .bind(uid)
                .execute(&st.pool)
                .await?;
        }
    }
    Ok(Json(Created { id }))
}

pub async fn update_integration(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(mut i): Body<store::IntegrationInput>,
) -> ApiResult<()> {
    need_integration(&st, &viewer, &id, Access::Full).await?;
    let row = store::row(&st.pool, &id)
        .await?
        .ok_or_else(|| not_found("integration"))?;
    i.kind = row.kind; // the kind never changes
    let saved = store::saved_secret_kinds(&st.pool, &id).await?;
    let i = i.validate(&saved).map_err(bad)?;
    store::update(&st.pool, &st.secrets, &id, &i).await?;
    Ok(Json(()))
}

pub async fn delete_integration(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<()> {
    let id = web::edit_api::integration_id(&st, &viewer, &id).await?;
    need_integration(&st, &viewer, &id, Access::Full).await?;
    store::delete(&st.pool, &id).await?;
    Ok(Json(()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestInput {
    /// When editing: fill in secrets left blank from the saved integration.
    id: Option<String>,
    #[serde(flatten)]
    input: store::IntegrationInput,
}

#[derive(Serialize)]
pub struct TestResult {
    pub ok: bool,
    pub message: String,
}

/// Try to reach an integration with these details and secrets.
pub async fn try_connect(
    st: &web::AppState,
    input: &store::IntegrationInput,
    secrets: std::collections::HashMap<String, String>,
) -> TestResult {
    let ctx = Arc::new(Context {
        integ: integrations::Integration {
            id: "test".into(),
            name: input.name.clone(),
            kind: input.kind.clone(),
            url: input.url.clone(),
            external_url: input.external_url.clone(),
            secrets,
        },
        client: st.client.clone(),
    });
    match integrations::test(ctx).await {
        Ok(()) => TestResult {
            ok: true,
            message: "Connected.".into(),
        },
        Err(e) => TestResult {
            ok: false,
            message: e.to_string(),
        },
    }
}

/// Try the address and credentials in the form, before saving them.
pub async fn test_integration(
    State(st): Shared,
    viewer: Viewer,
    Body(t): Body<TestInput>,
) -> ApiResult<TestResult> {
    let mut input = t.input;
    let mut secrets = std::collections::HashMap::new();
    let mut saved = Vec::new();
    if let Some(id) = &t.id {
        need_integration(&st, &viewer, id, Access::Full).await?;
        let existing = store::load(&st.pool, &st.secrets, id)
            .await?
            .ok_or_else(|| not_found("integration"))?;
        input.kind = existing.kind;
        saved = existing.secrets.keys().cloned().collect();
        secrets = existing.secrets;
    } else {
        need(&viewer, "integration-create")?;
    }
    let input = input.validate(&saved).map_err(bad)?;
    secrets.extend(input.secrets.clone());
    Ok(Json(try_connect(&st, &input, secrets).await))
}

pub async fn integration_grants(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<Vec<Grant>> {
    need_integration(&st, &viewer, &id, Access::Full).await?;
    Ok(Json(
        boards::grants(&st.pool, "integration_permissions", "integration_id", &id).await?,
    ))
}

pub async fn set_integration_grants(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(grants): Body<Vec<Grant>>,
) -> ApiResult<()> {
    need_integration(&st, &viewer, &id, Access::Full).await?;
    let grants = clean_grants(grants, &["use", "interact", "full"])?;
    boards::set_grants(
        &st.pool,
        "integration_permissions",
        "integration_id",
        &id,
        &grants,
    )
    .await?;
    Ok(Json(()))
}

/// Keep only well-formed grants: one of user or group, and a known permission.
pub fn clean_grants(grants: Vec<Grant>, allowed: &[&str]) -> Result<Vec<Grant>, ApiError> {
    grants
        .into_iter()
        .map(|g| {
            let user = g.user_id.filter(|u| !u.is_empty());
            let group = g.group_id.filter(|u| !u.is_empty());
            if user.is_some() == group.is_some() || !allowed.contains(&g.permission.as_str()) {
                return Err(bad("Each permission needs a user or a group, and a level."));
            }
            Ok(Grant {
                user_id: user,
                group_id: group,
                permission: g.permission,
            })
        })
        .collect()
}

// --- search engines ------------------------------------------------------------------------

pub async fn create_search_engine(
    State(st): Shared,
    viewer: Viewer,
    Body(e): Body<SearchEngineInput>,
) -> ApiResult<Created> {
    need(&viewer, "search-engine-create")?;
    let e = e.validate().map_err(bad)?;
    Ok(Json(Created {
        id: catalog::save_search_engine(&st.pool, None, &e).await?,
    }))
}

pub async fn update_search_engine(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(e): Body<SearchEngineInput>,
) -> ApiResult<()> {
    need(&viewer, "search-engine-modify-all")?;
    catalog::search_engine(&st.pool, &id)
        .await?
        .ok_or_else(|| not_found("search engine"))?;
    let e = e.validate().map_err(bad)?;
    catalog::save_search_engine(&st.pool, Some(&id), &e).await?;
    Ok(Json(()))
}

pub async fn delete_search_engine(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<()> {
    need(&viewer, "search-engine-full-all")?;
    catalog::delete_search_engine(&st.pool, &id).await?;
    Ok(Json(()))
}

// --- users ---------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInput {
    name: String,
    email: Option<String>,
    password: Option<String>,
    #[serde(default)]
    groups: Vec<String>,
}

pub async fn create_user(
    State(st): Shared,
    viewer: Viewer,
    Body(u): Body<UserInput>,
) -> ApiResult<Created> {
    need_admin(&viewer)?;
    let name = people::valid_username(&u.name).map_err(bad)?;
    let password = u.password.unwrap_or_default();
    people::valid_password(&password).map_err(bad)?;
    let id = people::create_user(
        &st.pool,
        &name,
        u.email.as_deref().map(str::trim),
        &password,
    )
    .await?;
    for g in u.groups.iter().filter(|g| *g != EVERYONE) {
        people::add_member(&st.pool, g, &id).await?;
    }
    Ok(Json(Created { id }))
}

pub async fn update_user(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(u): Body<UserInput>,
) -> ApiResult<()> {
    need_admin(&viewer)?;
    people::user(&st.pool, &id)
        .await?
        .ok_or_else(|| not_found("user"))?;
    let name = people::valid_username(&u.name).map_err(bad)?;
    people::update_user(&st.pool, &id, &name, u.email.as_deref().map(str::trim)).await?;
    Ok(Json(()))
}

#[derive(Deserialize)]
pub struct NewPassword {
    password: String,
}

pub async fn set_user_password(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(p): Body<NewPassword>,
) -> ApiResult<()> {
    need_admin(&viewer)?;
    people::valid_password(&p.password).map_err(bad)?;
    people::set_password(&st.pool, &id, &p.password).await?;
    Ok(Json(()))
}

pub async fn delete_user(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<()> {
    need_admin(&viewer)?;
    if viewer.id() == Some(id.as_str()) {
        return Err(bad("You can't delete yourself. Ask another administrator."));
    }
    let admins = people::admin_ids(&st.pool).await?;
    if admins.len() == 1 && admins[0] == id {
        return Err(bad(
            "That's the last administrator. Make someone else an administrator first.",
        ));
    }
    people::delete_user(&st.pool, &id).await?;
    Ok(Json(()))
}

// --- groups --------------------------------------------------------------------------------

pub async fn create_group(
    State(st): Shared,
    viewer: Viewer,
    Body(g): Body<GroupInput>,
) -> ApiResult<Created> {
    need_admin(&viewer)?;
    let g = g.validate().map_err(bad)?;
    Ok(Json(Created {
        id: people::save_group(&st.pool, None, &g).await?,
    }))
}

pub async fn update_group(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(g): Body<GroupInput>,
) -> ApiResult<()> {
    need_admin(&viewer)?;
    let before = people::group(&st.pool, &id)
        .await?
        .ok_or_else(|| not_found("group"))?;
    let mut g = g.validate().map_err(bad)?;
    if id == EVERYONE {
        g.name = before.group.name; // the built-in group keeps its name
    }
    people::save_group(&st.pool, Some(&id), &g).await?;
    // Never leave Hearth without an administrator.
    if people::admin_ids(&st.pool).await?.is_empty() {
        let restore = GroupInput {
            name: g.name,
            members: before.members,
            permissions: before.permissions,
        };
        people::save_group(&st.pool, Some(&id), &restore).await?;
        return Err(bad(
            "That would leave no administrators, so nothing was changed.",
        ));
    }
    Ok(Json(()))
}

pub async fn delete_group(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<()> {
    need_admin(&viewer)?;
    if id == EVERYONE {
        return Err(bad("The everyone group can't be deleted."));
    }
    let admins_before = people::admin_ids(&st.pool).await?;
    let detail = people::group(&st.pool, &id)
        .await?
        .ok_or_else(|| not_found("group"))?;
    if detail.permissions.iter().any(|p| p == "admin") {
        let others: Vec<_> = admins_before
            .iter()
            .filter(|a| !detail.members.contains(a))
            .collect();
        if others.is_empty() {
            return Err(bad("Deleting this group would leave no administrators."));
        }
    }
    people::delete_group(&st.pool, &id).await?;
    Ok(Json(()))
}

// --- server settings -----------------------------------------------------------------------

#[derive(Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerSettings {
    /// The board anonymous visitors and users without their own home board see at `/`.
    pub home_board_id: Option<String>,
    /// The engine used when a search has no short-name prefix.
    pub default_search_engine_id: Option<String>,
    pub open_search_in_new_tab: bool,
    /// Seconds between app status checks.
    pub status_interval: u64,
}

pub async fn load_server_settings(pool: &sqlx::SqlitePool) -> ServerSettings {
    ServerSettings {
        home_board_id: db::get_setting(pool, "homeBoardId").await.ok().flatten(),
        default_search_engine_id: db::get_setting(pool, "defaultSearchEngineId")
            .await
            .ok()
            .flatten(),
        open_search_in_new_tab: db::get_setting(pool, "openSearchInNewTab")
            .await
            .ok()
            .flatten()
            .unwrap_or(false),
        status_interval: db::get_setting(pool, "statusInterval")
            .await
            .ok()
            .flatten()
            .unwrap_or(30),
    }
}

pub async fn save_server_settings(
    State(st): Shared,
    viewer: Viewer,
    Body(s): Body<ServerSettings>,
) -> ApiResult<()> {
    need_admin(&viewer)?;
    db::set_setting(
        &st.pool,
        "homeBoardId",
        &s.home_board_id.filter(|v| !v.is_empty()),
    )
    .await?;
    db::set_setting(
        &st.pool,
        "defaultSearchEngineId",
        &s.default_search_engine_id.filter(|v| !v.is_empty()),
    )
    .await?;
    db::set_setting(&st.pool, "openSearchInNewTab", &s.open_search_in_new_tab).await?;
    db::set_setting(
        &st.pool,
        "statusInterval",
        &s.status_interval.clamp(10, 3600),
    )
    .await?;
    st.status.wake.notify_one();
    Ok(Json(()))
}
