//! Reads for scripts and the `hearth` command line: the same JSON the board and Manage pages
//! embed, plus API tokens. The web pages don't use these; they get their data with the page.

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::board_api::board_for;
use super::pages::{access_name, manage_data, viewer_json};
use super::{ApiResult, Body, Shared, bad, forbidden, not_found};
use crate::auth::{self, Viewer};
use crate::boards;
use crate::permissions::Access;
use crate::{scenes, tokens, widgets};

/// Who the token or session belongs to.
pub async fn me(viewer: Viewer) -> ApiResult<Value> {
    let mut v = viewer_json(&viewer);
    v["user"] = json!(viewer.user);
    v["groups"] = json!(viewer.groups);
    Ok(Json(v))
}

/// The boards this viewer can see, with their access.
pub async fn boards(State(st): Shared, viewer: Viewer) -> ApiResult<Vec<Value>> {
    let mut out = Vec::new();
    for b in boards::list(&st.pool).await? {
        if let Some(a) = auth::board_access(
            &st.pool,
            &viewer,
            &b.id,
            b.is_public,
            b.creator_id.as_deref(),
        )
        .await?
        {
            out.push(json!({ "id": b.id, "name": b.name, "isPublic": b.is_public, "access": access_name(a) }));
        }
    }
    Ok(Json(out))
}

/// One board (by id or name): its settings, sections and items, and the scenes it can use.
pub async fn board(State(st): Shared, viewer: Viewer, Path(id): Path<String>) -> ApiResult<Value> {
    let (b, a) = board_for(&st, &viewer, &id, Access::View).await?;
    let content = boards::content(&st.pool, &b.id).await?;
    Ok(Json(json!({
        "board": { "id": b.id, "name": b.name, "isPublic": b.is_public, "appearance": b.appearance() },
        "access": access_name(a),
        "sections": content.sections,
        "items": content.items,
        "scenes": scenes::SCENES.iter().map(|s| s.id).collect::<Vec<_>>(),
        "rowsPerCell": widgets::ROWS_PER_CELL,
    })))
}

/// The Manage area's data: boards, apps, integrations and integration kinds, search engines,
/// server settings, and for administrators users and groups.
pub async fn manage(State(st): Shared, viewer: Viewer) -> ApiResult<Value> {
    if !viewer.signed_in() {
        return Err(forbidden());
    }
    Ok(Json(manage_data(&st, &viewer).await))
}

// --- API tokens ------------------------------------------------------------------------------

pub async fn list_tokens(State(st): Shared, viewer: Viewer) -> ApiResult<Vec<tokens::Token>> {
    let uid = viewer.id().ok_or_else(forbidden)?;
    Ok(Json(tokens::list(&st.pool, uid).await?))
}

#[derive(Deserialize)]
pub struct TokenInput {
    name: String,
}

#[derive(Serialize)]
pub struct NewToken {
    id: String,
    name: String,
    token: String,
}

pub async fn create_token(
    State(st): Shared,
    viewer: Viewer,
    Body(i): Body<TokenInput>,
) -> ApiResult<NewToken> {
    let uid = viewer.id().ok_or_else(forbidden)?;
    let name = tokens::valid_name(&i.name).map_err(bad)?;
    let (id, token) = tokens::create(&st.pool, uid, &name).await?;
    Ok(Json(NewToken { id, name, token }))
}

pub async fn revoke_token(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<()> {
    let uid = viewer.id().ok_or_else(forbidden)?;
    if !tokens::revoke(&st.pool, uid, &id).await? {
        return Err(not_found("token"));
    }
    Ok(Json(()))
}
