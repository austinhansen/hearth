//! Boards: create, configure, save the grid, and serve each item's data and actions.
//!
//! Who may do what, as in Homarr: viewing a board shows its items' data (that's how a public
//! board shows Sonarr's calendar to visitors); changing the board needs "modify"; renaming,
//! visibility, access and deleting need "full". Acting through an integration (pausing a
//! download, switching off ad blocking) needs "interact" on that integration.

use std::collections::HashSet;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::manage_api::clean_grants;
use super::{ApiError, ApiResult, AppState, Body, Shared, bad, forbidden, need, not_found};
use crate::auth::{self, Viewer};
use crate::boards::{self, Appearance, BoardRow, Content, Grant};
use crate::integrations::{self, Context, store};
use crate::people;
use crate::permissions::Access;
use crate::widgets::{self, Attached, WidgetCtx};

#[derive(Serialize)]
pub struct Created {
    id: String,
    name: String,
}

/// The board (by id or name), if the viewer has at least `level` on it.
pub async fn board_for(
    st: &AppState,
    v: &Viewer,
    id: &str,
    level: Access,
) -> Result<(BoardRow, Access), ApiError> {
    let b = match boards::by_id(&st.pool, id).await? {
        Some(b) => b,
        None => boards::by_name(&st.pool, id)
            .await?
            .ok_or_else(|| not_found("board"))?,
    };
    match auth::board_access(&st.pool, v, &b.id, b.is_public, b.creator_id.as_deref()).await? {
        Some(a) if a >= level => Ok((b, a)),
        Some(_) => Err(forbidden()),
        None => Err(not_found("board")),
    }
}

#[derive(Deserialize)]
pub struct NameInput {
    name: String,
    #[serde(default)]
    public: bool,
}

pub async fn create(
    State(st): Shared,
    viewer: Viewer,
    Body(i): Body<NameInput>,
) -> ApiResult<Created> {
    need(&viewer, "board-create")?;
    let name = boards::valid_name(&i.name).map_err(bad)?;
    let id = boards::create(&st.pool, &name, i.public, viewer.id()).await?;
    Ok(Json(Created { id, name }))
}

pub async fn duplicate(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(i): Body<NameInput>,
) -> ApiResult<Created> {
    need(&viewer, "board-create")?;
    let (b, _) = board_for(&st, &viewer, &id, Access::View).await?;
    let name = boards::valid_name(&i.name).map_err(bad)?;
    let new_id = boards::duplicate(&st.pool, &b.id, &name, viewer.id())
        .await?
        .ok_or_else(|| not_found("board"))?;
    Ok(Json(Created { id: new_id, name }))
}

pub async fn rename(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(i): Body<NameInput>,
) -> ApiResult<()> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Full).await?;
    boards::rename(&st.pool, &b.id, &boards::valid_name(&i.name).map_err(bad)?).await?;
    Ok(Json(()))
}

#[derive(Deserialize)]
pub struct Visibility {
    public: bool,
}

pub async fn set_visibility(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(v): Body<Visibility>,
) -> ApiResult<()> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Full).await?;
    boards::set_public(&st.pool, &b.id, v.public).await?;
    Ok(Json(()))
}

pub async fn save_appearance(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(a): Body<Appearance>,
) -> ApiResult<Appearance> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Modify).await?;
    let a = a.normalized();
    boards::save_appearance(&st.pool, &b.id, &a).await?;
    Ok(Json(a))
}

pub async fn delete(State(st): Shared, viewer: Viewer, Path(id): Path<String>) -> ApiResult<()> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Full).await?;
    boards::delete(&st.pool, &b.id).await?;
    Ok(Json(()))
}

pub async fn grants(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<Vec<Grant>> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Full).await?;
    Ok(Json(
        boards::grants(&st.pool, "board_permissions", "board_id", &b.id).await?,
    ))
}

pub async fn set_grants(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(g): Body<Vec<Grant>>,
) -> ApiResult<()> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Full).await?;
    let g = clean_grants(g, &["view", "modify", "full"])?;
    boards::set_grants(&st.pool, "board_permissions", "board_id", &b.id, &g).await?;
    Ok(Json(()))
}

/// Make this board the viewer's own home board.
pub async fn set_home(State(st): Shared, viewer: Viewer, Path(id): Path<String>) -> ApiResult<()> {
    let uid = viewer.id().ok_or_else(forbidden)?.to_string();
    let (b, _) = board_for(&st, &viewer, &id, Access::View).await?;
    people::set_home_board(&st.pool, &uid, Some(&b.id)).await?;
    Ok(Json(()))
}

/// Integrations the viewer may attach to items.
pub async fn usable_integrations(
    st: &AppState,
    v: &Viewer,
) -> Result<Vec<store::IntegrationRow>, ApiError> {
    let mut out = Vec::new();
    for i in store::list(&st.pool).await? {
        if auth::integration_access(&st.pool, v, &i.id)
            .await?
            .is_some()
        {
            out.push(i);
        }
    }
    Ok(out)
}

pub async fn save_content(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(c): Body<Content>,
) -> ApiResult<Content> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Modify).await?;
    let id = b.id.clone();
    if boards::uses_foreign_ids(&st.pool, &id, &c).await? {
        return Err(bad("Some items belong to another board. Reload the page."));
    }
    let previous = boards::content(&st.pool, &id).await?;
    let may_use: HashSet<String> = usable_integrations(&st, &viewer)
        .await?
        .into_iter()
        .map(|i| i.id)
        .collect();
    let c = boards::validate_content(c, b.appearance().column_count, &previous, &may_use)
        .map_err(bad)?;
    boards::save_content(&st.pool, &id, &c).await?;
    Ok(Json(c))
}

// --- item data and actions -------------------------------------------------------------------

/// Load the integrations attached to an item, with whether the viewer may act on each.
async fn attach(st: &AppState, v: &Viewer, ids: &[String]) -> Result<Vec<Attached>, ApiError> {
    let mut out = Vec::new();
    for id in ids {
        let Some(integ) = store::load(&st.pool, &st.secrets, id).await? else {
            continue;
        };
        let access = auth::integration_access(&st.pool, v, id).await?;
        out.push(Attached {
            id: integ.id.clone(),
            name: integ.name.clone(),
            kind: integ.kind.clone(),
            interact: access.is_some_and(|a| a >= Access::Modify),
            ctx: Arc::new(Context {
                integ,
                client: st.client.clone(),
            }),
        });
    }
    Ok(out)
}

#[derive(Serialize)]
pub struct DataOut {
    data: Value,
}

async fn run_data(ctx: WidgetCtx, kind: &str) -> ApiResult<DataOut> {
    let Some(f) = widgets::REGISTRY.data.get(kind) else {
        return Ok(Json(DataOut { data: Value::Null }));
    };
    f(Arc::new(ctx))
        .await
        .map(|data| Json(DataOut { data }))
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))
}

pub async fn item_data(
    State(st): Shared,
    viewer: Viewer,
    Path(item_id): Path<String>,
) -> ApiResult<DataOut> {
    let (board_id, item) = boards::item(&st.pool, &item_id)
        .await?
        .ok_or_else(|| not_found("item"))?;
    let (_, access) = board_for(&st, &viewer, &board_id, Access::View).await?;
    let def = widgets::REGISTRY
        .def(&item.kind)
        .ok_or_else(|| bad("Unknown widget."))?;
    let ctx = WidgetCtx {
        integrations: attach(&st, &viewer, &item.integration_ids).await?,
        options: def.resolve_options(&item.options),
        st: st.clone(),
        viewer,
        item_id: Some(item_id),
        board_id,
        board_access: access,
    };
    run_data(ctx, &item.kind).await
}

/// The weather for a board's header: the weather widget's data, from the board's header
/// weather settings. Anyone who may view the board may ask.
pub async fn header_weather(
    State(st): Shared,
    viewer: Viewer,
    Path(board_id): Path<String>,
) -> ApiResult<DataOut> {
    let (b, access) = board_for(&st, &viewer, &board_id, Access::View).await?;
    let a = b.appearance();
    if a.header_weather == "off" {
        return Err(bad("This board doesn't show weather in its header."));
    }
    if !a.header_weather_options["location"].is_object() {
        return Err(bad(
            "Choose a place for the header's weather in Board settings → Weather.",
        ));
    }
    let def = widgets::REGISTRY
        .def("weather")
        .ok_or_else(|| bad("Unknown widget."))?;
    let ctx = WidgetCtx {
        integrations: Vec::new(),
        options: def.resolve_options(&a.header_weather_options),
        st: st.clone(),
        viewer,
        item_id: None,
        board_id: b.id,
        board_access: access,
    };
    run_data(ctx, "weather").await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewInput {
    kind: String,
    #[serde(default)]
    options: Value,
    #[serde(default)]
    integration_ids: Vec<String>,
}

/// Data for an item being edited and not saved yet.
pub async fn preview(
    State(st): Shared,
    viewer: Viewer,
    Path(board_id): Path<String>,
    Body(p): Body<PreviewInput>,
) -> ApiResult<DataOut> {
    let (b, access) = board_for(&st, &viewer, &board_id, Access::Modify).await?;
    let board_id = b.id;
    for id in &p.integration_ids {
        if auth::integration_access(&st.pool, &viewer, id)
            .await?
            .is_none()
        {
            return Err(forbidden());
        }
    }
    let def = widgets::REGISTRY
        .def(&p.kind)
        .ok_or_else(|| bad("Unknown widget."))?;
    let ctx = WidgetCtx {
        integrations: attach(&st, &viewer, &p.integration_ids).await?,
        options: def.resolve_options(&p.options),
        st: st.clone(),
        viewer,
        item_id: None,
        board_id,
        board_access: access,
    };
    run_data(ctx, &p.kind).await
}

pub async fn item_action(
    State(st): Shared,
    viewer: Viewer,
    Path(item_id): Path<String>,
    Body(payload): Body<Value>,
) -> ApiResult<Value> {
    let (board_id, item) = boards::item(&st.pool, &item_id)
        .await?
        .ok_or_else(|| not_found("item"))?;
    let (_, access) = board_for(&st, &viewer, &board_id, Access::View).await?;
    let def = widgets::REGISTRY
        .def(&item.kind)
        .ok_or_else(|| bad("Unknown widget."))?;
    let f = widgets::REGISTRY
        .actions
        .get(item.kind.as_str())
        .ok_or_else(|| bad("This widget has no actions."))?;
    let ctx = WidgetCtx {
        integrations: attach(&st, &viewer, &item.integration_ids).await?,
        options: def.resolve_options(&item.options),
        st: st.clone(),
        viewer,
        item_id: Some(item_id),
        board_id,
        board_access: access,
    };
    let out = f(Arc::new(ctx), payload)
        .await
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))?;
    for id in &item.integration_ids {
        integrations::invalidate(id);
    }
    Ok(Json(out))
}
