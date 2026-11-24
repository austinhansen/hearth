//! Changes one thing at a time, for scripts, agents and the `hearth` command line: a board
//! setting, a section, an item, an app, an integration. Everything is found by id or name,
//! option values are checked against the widget's definition (and may be written as a person
//! would type them), and mistakes come back as messages listing what would work.
//!
//! The board editor saves the whole board instead (`board_api::save_content`); both go
//! through `boards::clean_item`.

use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::api::find_places;
use super::board_api::{board_for, usable_integrations};
use super::manage_api::{TestResult, try_connect};
use super::pages::access_name;
use super::{ApiError, ApiResult, AppState, Body, Shared, bad, forbidden, need, not_found};
use crate::auth::{self, Viewer};
use crate::boards::{self, Appearance, BoardRow, Content, Item, Section};
use crate::catalog::{self, AppInput};
use crate::integrations::{self, store};
use crate::permissions::Access;
use crate::widgets::values::{self, OptValue};
use crate::widgets::{self, WidgetDef};
use crate::{db, fonts, scenes};

// --- boards ----------------------------------------------------------------------------------

fn board_json(b: &BoardRow, access: Access) -> Value {
    json!({ "id": b.id, "name": b.name, "isPublic": b.is_public, "access": access_name(access), "appearance": b.appearance() })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardPatch {
    name: Option<String>,
    public: Option<bool>,
    /// Only the settings to change.
    appearance: Option<Map<String, Value>>,
}

/// Rename a board, make it public or private, or change some of its appearance.
pub async fn update_board(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(p): Body<BoardPatch>,
) -> ApiResult<Value> {
    let level = if p.name.is_some() || p.public.is_some() {
        Access::Full
    } else {
        Access::Modify
    };
    let (b, _) = board_for(&st, &viewer, &id, level).await?;
    if let Some(changes) = p.appearance {
        let a = merge_appearance(b.appearance(), changes).map_err(bad)?;
        boards::save_appearance(&st.pool, &b.id, &a).await?;
    }
    if let Some(name) = p.name {
        boards::rename(&st.pool, &b.id, &boards::valid_name(&name).map_err(bad)?).await?;
    }
    if let Some(public) = p.public {
        boards::set_public(&st.pool, &b.id, public).await?;
    }
    let (b, access) = board_for(&st, &viewer, &b.id, Access::View).await?;
    Ok(Json(board_json(&b, access)))
}

/// Apply some appearance settings, given as JSON or as text ("12", "true").
fn merge_appearance(
    current: Appearance,
    changes: Map<String, Value>,
) -> Result<Appearance, String> {
    let mut a = serde_json::to_value(current)
        .unwrap_or_default()
        .as_object()
        .cloned()
        .unwrap_or_default();
    for (k, v) in changes {
        let Some(old) = a.get(&k) else {
            let keys: Vec<&str> = a.keys().map(String::as_str).collect();
            return Err(format!(
                "Boards have no setting “{k}”. Settings: {}.",
                keys.join(", ")
            ));
        };
        let text = v.as_str().map(|t| t.trim().to_owned());
        let text = text.as_deref();
        let v = if ["blur", "glass", "dim"].contains(&k.as_str()) {
            // Frost, tint and dim: a number, or null (or "scene") for the scene's own.
            match (&v, text) {
                (Value::Null, _) => Value::Null,
                (_, Some(t))
                    if t.is_empty()
                        || t.eq_ignore_ascii_case("scene")
                        || t.eq_ignore_ascii_case("null") =>
                {
                    Value::Null
                }
                (_, Some(t)) => json!(t.parse::<i64>().map_err(|_| format!(
                    "{k} needs a whole number, or null for the scene's own, not “{t}”."
                ))?),
                (Value::Number(_), None) => v,
                _ => {
                    return Err(format!(
                        "{k} needs a whole number, or null for the scene's own."
                    ));
                }
            }
        } else {
            match (old, text) {
                (Value::Number(_), Some(t)) => json!(t.parse::<i64>().map_err(|_| format!("{k} needs a whole number, not “{t}”."))?),
                (Value::Bool(_), Some(t)) => json!(matches!(t.to_ascii_lowercase().as_str(), "true" | "yes" | "on" | "1")),
                (Value::Object(_), Some(t)) => serde_json::from_str::<Value>(t)
                    .ok()
                    .filter(Value::is_object)
                    .ok_or_else(|| format!("{k} needs a JSON object, like {{\"location\": {{\"name\": \"Lisbon\", \"latitude\": 38.72, \"longitude\": -9.14}}}}."))?,
                _ => v,
            }
        };
        if k == "scene" {
            let scene = v.as_str().unwrap_or("");
            if scene != "custom" && scene != scenes::RANDOM && scenes::get(scene).is_none() {
                let ids: Vec<&str> = scenes::SCENES.iter().map(|s| s.id).collect();
                return Err(format!(
                    "scene is one of: {}, random, or custom (with backgroundImageUrl).",
                    ids.join(", ")
                ));
            }
        }
        for (key, choices) in [
            ("headerTitle", boards::HEADER_TITLE),
            ("headerSearch", boards::HEADER_SEARCH),
            ("headerAlign", boards::HEADER_ALIGN),
            ("headerSize", boards::HEADER_SIZE),
            ("headerWeather", boards::HEADER_WEATHER),
            ("headerWeatherSide", boards::HEADER_WEATHER_SIDE),
        ] {
            if k == key && !choices.contains(&v.as_str().unwrap_or("")) {
                return Err(format!("{key} is one of: {}.", choices.join(", ")));
            }
        }
        if k == "font" && fonts::get(v.as_str().unwrap_or("")).is_none() {
            let ids: Vec<&str> = fonts::FONTS.iter().map(|f| f.id).collect();
            return Err(format!("font is one of: {}.", ids.join(", ")));
        }
        if k == "shuffleGroup" && !scenes::is_group(v.as_str().unwrap_or("")) {
            let mut groups: Vec<&str> = scenes::SCENES.iter().map(|s| s.group).collect();
            groups.dedup();
            return Err(format!(
                "shuffleGroup is empty (every scene) or one of: {}.",
                groups.join(", ")
            ));
        }
        if k == "shuffleMinutes"
            && !v
                .as_u64()
                .is_some_and(|m| scenes::SHUFFLE_MINUTES.iter().any(|&x| u64::from(x) == m))
        {
            return Err("shuffleMinutes is one of 0 (every visit), 15, 60, 360 or 1440.".into());
        }
        a.insert(k, v);
    }
    let a: Appearance = serde_json::from_value(Value::Object(a))
        .map_err(|e| format!("That appearance isn't valid: {e}."))?;
    Ok(a.normalized())
}

// --- sections --------------------------------------------------------------------------------

/// A section by id or category name; with `None`, the top one.
fn find_section<'a>(c: &'a Content, which: Option<&str>) -> Result<&'a Section, ApiError> {
    let Some(which) = which.map(str::trim).filter(|w| !w.is_empty()) else {
        return c
            .sections
            .first()
            .ok_or_else(|| bad("This board has no sections."));
    };
    c.sections
        .iter()
        .find(|s| s.id == which)
        .or_else(|| {
            c.sections
                .iter()
                .find(|s| !s.name.is_empty() && s.name.eq_ignore_ascii_case(which))
        })
        .ok_or_else(|| {
            let names: Vec<String> = c
                .sections
                .iter()
                .map(|s| {
                    if s.name.is_empty() {
                        format!("{} (the top section)", s.id)
                    } else {
                        format!("“{}” ({})", s.name, s.id)
                    }
                })
                .collect();
            ApiError(
                axum::http::StatusCode::NOT_FOUND,
                format!(
                    "There's no section “{which}”. Sections: {}.",
                    names.join(", ")
                ),
            )
        })
}

pub async fn list_sections(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<Vec<Section>> {
    let (b, _) = board_for(&st, &viewer, &id, Access::View).await?;
    Ok(Json(boards::content(&st.pool, &b.id).await?.sections))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectionInput {
    name: Option<String>,
    collapsed: Option<bool>,
}

/// Add a named category at the bottom of the board.
pub async fn add_section(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(i): Body<SectionInput>,
) -> ApiResult<Section> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Modify).await?;
    let name = db::clip(i.name.as_deref().unwrap_or(""), 80);
    if name.is_empty() {
        return Err(bad("Give the section a name."));
    }
    let mut s = boards::add_section(&st.pool, &b.id, &name).await?;
    if i.collapsed == Some(true) {
        s.collapsed = true;
        boards::update_section(&st.pool, &b.id, &s).await?;
    }
    Ok(Json(s))
}

pub async fn update_section(
    State(st): Shared,
    viewer: Viewer,
    Path((id, section)): Path<(String, String)>,
    Body(i): Body<SectionInput>,
) -> ApiResult<Section> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Modify).await?;
    let content = boards::content(&st.pool, &b.id).await?;
    let mut s = find_section(&content, Some(&section))?.clone();
    if let Some(name) = i.name {
        if s.kind != "category" {
            return Err(bad(
                "The top section has no name. Add a named section instead.",
            ));
        }
        s.name = db::clip(&name, 80);
        if s.name.is_empty() {
            return Err(bad("Give the section a name."));
        }
    }
    if let Some(c) = i.collapsed {
        s.collapsed = c;
    }
    boards::update_section(&st.pool, &b.id, &s).await?;
    Ok(Json(s))
}

#[derive(Deserialize)]
pub struct RemoveSection {
    /// "move" (the default) puts the section's items at the bottom of the top section;
    /// "delete" removes them with it.
    #[serde(default)]
    items: Option<String>,
}

pub async fn remove_section(
    State(st): Shared,
    viewer: Viewer,
    Path((id, section)): Path<(String, String)>,
    Query(q): Query<RemoveSection>,
) -> ApiResult<Value> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Modify).await?;
    let content = boards::content(&st.pool, &b.id).await?;
    let target = find_section(&content, Some(&section))?;
    let top = find_section(&content, None)?;
    if target.id == top.id {
        return Err(bad(
            "That's the top section. Every board keeps one, so it can't be removed.",
        ));
    }
    let move_to = match q.items.as_deref().unwrap_or("move") {
        "move" => {
            let below = content
                .items
                .iter()
                .filter(|i| i.section_id == top.id)
                .map(|i| i.y + i.h)
                .max()
                .unwrap_or(0);
            Some((top.id.as_str(), below))
        }
        "delete" => None,
        other => return Err(bad(format!("items is move or delete, not “{other}”."))),
    };
    let moved = boards::remove_section(&st.pool, &b.id, &target.id, move_to).await?;
    Ok(Json(
        json!({ "removed": target.id, "name": target.name, "itemsMovedToTop": moved }),
    ))
}

// --- items -----------------------------------------------------------------------------------

/// An item on the board, by id or a unique start of it (as with git).
fn find_item<'a>(c: &'a Content, which: &str) -> Result<&'a Item, ApiError> {
    if let Some(i) = c.items.iter().find(|i| i.id == which) {
        return Ok(i);
    }
    let hits: Vec<&Item> = if which.len() >= 4 {
        c.items.iter().filter(|i| i.id.starts_with(which)).collect()
    } else {
        vec![]
    };
    match hits.as_slice() {
        [i] => Ok(i),
        [] => Err(ApiError(
            axum::http::StatusCode::NOT_FOUND,
            format!(
                "There's no item “{which}” on this board. GET /api/boards/{{board}}/items lists them."
            ),
        )),
        _ => Err(bad(format!(
            "“{which}” is the start of more than one item's id; give more of it."
        ))),
    }
}

pub async fn list_items(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
) -> ApiResult<Vec<Item>> {
    let (b, _) = board_for(&st, &viewer, &id, Access::View).await?;
    Ok(Json(boards::content(&st.pool, &b.id).await?.items))
}

pub async fn get_item(
    State(st): Shared,
    viewer: Viewer,
    Path((id, item)): Path<(String, String)>,
) -> ApiResult<Item> {
    let (b, _) = board_for(&st, &viewer, &id, Access::View).await?;
    let content = boards::content(&st.pool, &b.id).await?;
    Ok(Json(find_item(&content, &item)?.clone()))
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemInput {
    /// The widget, such as clock or calendar (`GET /api/widgets`). Only when adding.
    kind: Option<String>,
    /// Options to set. Values are checked against the widget; `null` resets one to its default.
    options: Map<String, Value>,
    /// Section id or category name.
    section: Option<String>,
    x: Option<u32>,
    y: Option<u32>,
    w: Option<u32>,
    h: Option<u32>,
    /// Integration ids or names. Replaces what's attached.
    integrations: Option<Vec<String>>,
    /// Shown above the item; empty for none.
    title: Option<String>,
}

pub async fn add_item(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(i): Body<ItemInput>,
) -> ApiResult<Item> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Modify).await?;
    let columns = b.appearance().column_count;
    let content = boards::content(&st.pool, &b.id).await?;
    let kind = i.kind.as_deref().ok_or_else(|| bad("Say what kind of item to add, such as {\"kind\": \"clock\"}. GET /api/widgets lists them."))?;
    let def = widget(kind)?;
    let section = find_section(&content, i.section.as_deref())?.id.clone();
    let (w, h) = (
        i.w.unwrap_or(def.size.0).clamp(1, columns),
        i.h.unwrap_or(def.size.1),
    );
    let (x, y) = match (i.x, i.y) {
        (None, None) => boards::free_spot(&content.items, &section, w, h, columns, None),
        (x, y) => (x.unwrap_or(0), y.unwrap_or(0)),
    };
    let mut options = Map::new();
    apply_options(&st, def, &mut options, i.options).await?;
    let usable = usable_integrations(&st, &viewer).await?;
    let integration_ids = match &i.integrations {
        Some(list) => list
            .iter()
            .map(|w| pick_integration(&usable, &[], w, def))
            .collect::<Result<Vec<_>, _>>()?,
        None => Vec::new(),
    };
    require_integration(def, &integration_ids, &usable)?;
    let mut item = Item {
        id: db::new_id(),
        section_id: section,
        kind: def.kind.to_string(),
        options: Value::Object(options),
        advanced_options: json!({ "title": i.title.unwrap_or_default() }),
        x,
        y,
        w,
        h,
        integration_ids,
    };
    boards::clean_item(&mut item, columns).map_err(bad)?;
    boards::save_item(&st.pool, &b.id, &item).await?;
    Ok(Json(item))
}

pub async fn update_item(
    State(st): Shared,
    viewer: Viewer,
    Path((id, which)): Path<(String, String)>,
    Body(i): Body<ItemInput>,
) -> ApiResult<Item> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Modify).await?;
    let columns = b.appearance().column_count;
    let content = boards::content(&st.pool, &b.id).await?;
    let mut item = find_item(&content, &which)?.clone();
    let def = widget(&item.kind)?;
    if let Some(k) = &i.kind
        && !k.eq_ignore_ascii_case(&item.kind)
    {
        return Err(bad(
            "An item's kind can't change. Remove it and add a new one.",
        ));
    }
    let mut options = item.options.as_object().cloned().unwrap_or_default();
    apply_options(&st, def, &mut options, i.options).await?;
    item.options = Value::Object(options);
    if let Some(s) = &i.section {
        let to = find_section(&content, Some(s))?.id.clone();
        if to != item.section_id {
            item.section_id = to;
            if i.x.is_none() && i.y.is_none() {
                (item.x, item.y) = boards::free_spot(
                    &content.items,
                    &item.section_id,
                    i.w.unwrap_or(item.w),
                    i.h.unwrap_or(item.h),
                    columns,
                    Some(&item.id),
                );
            }
        }
    }
    item.w = i.w.unwrap_or(item.w);
    item.h = i.h.unwrap_or(item.h);
    item.x = i.x.unwrap_or(item.x);
    item.y = i.y.unwrap_or(item.y);
    if let Some(list) = &i.integrations {
        let usable = usable_integrations(&st, &viewer).await?;
        let ids = list
            .iter()
            .map(|w| pick_integration(&usable, &item.integration_ids, w, def))
            .collect::<Result<Vec<_>, _>>()?;
        require_integration(def, &ids, &usable)?;
        item.integration_ids = ids;
    }
    if let Some(t) = i.title {
        item.advanced_options["title"] = json!(t);
    }
    boards::clean_item(&mut item, columns).map_err(bad)?;
    boards::save_item(&st.pool, &b.id, &item).await?;
    for id in &item.integration_ids {
        integrations::invalidate(id);
    }
    Ok(Json(item))
}

pub async fn remove_item(
    State(st): Shared,
    viewer: Viewer,
    Path((id, which)): Path<(String, String)>,
) -> ApiResult<Value> {
    let (b, _) = board_for(&st, &viewer, &id, Access::Modify).await?;
    let content = boards::content(&st.pool, &b.id).await?;
    let item = find_item(&content, &which)?;
    boards::delete_item(&st.pool, &b.id, &item.id).await?;
    Ok(Json(json!({ "removed": item.id, "kind": item.kind })))
}

fn widget(kind: &str) -> Result<&'static WidgetDef, ApiError> {
    widgets::REGISTRY
        .defs
        .iter()
        .find(|d| d.kind.eq_ignore_ascii_case(kind.trim()))
        .ok_or_else(|| {
            bad(format!(
                "There's no widget “{kind}”. GET /api/widgets lists them."
            ))
        })
}

/// Set (or with `null`, reset) options, checking each value and looking up place names.
async fn apply_options(
    st: &AppState,
    def: &WidgetDef,
    options: &mut Map<String, Value>,
    changes: Map<String, Value>,
) -> Result<(), ApiError> {
    if changes.is_empty() {
        return Ok(());
    }
    let apps = catalog::apps(&st.pool).await?;
    for (key, value) in changes {
        if value.is_null() {
            values::find(def, &key).map_err(bad)?;
            options.remove(&key);
            continue;
        }
        let v = match values::check(def, &key, &value, &apps).map_err(bad)? {
            OptValue::Ready(v) => v,
            OptValue::Place(name) => {
                let found = find_places(&st.client, &name).await?;
                let p = found.first().ok_or_else(|| {
                    bad(format!("Option {key}: can't find a place called “{name}”."))
                })?;
                json!({ "name": p.name, "latitude": p.latitude, "longitude": p.longitude })
            }
        };
        options.insert(key, v);
    }
    Ok(())
}

fn describe(list: &[&store::IntegrationRow]) -> String {
    list.iter()
        .map(|i| format!("“{}” ({}, {})", i.name, i.kind, i.id))
        .collect::<Vec<_>>()
        .join(", ")
}

/// An integration by id or name that the viewer may attach (or that's attached already),
/// and that this widget takes.
fn pick_integration(
    usable: &[store::IntegrationRow],
    attached: &[String],
    which: &str,
    def: &WidgetDef,
) -> Result<String, ApiError> {
    let which = which.trim();
    if attached.iter().any(|a| a == which) {
        return Ok(which.to_string());
    }
    let found = usable
        .iter()
        .find(|i| i.id == which)
        .or_else(|| usable.iter().find(|i| i.name.eq_ignore_ascii_case(which)));
    let fitting: Vec<&store::IntegrationRow> = usable
        .iter()
        .filter(|i| def.integrations.contains(&i.kind.as_str()))
        .collect();
    let Some(found) = found else {
        return Err(bad(if def.integrations.is_empty() {
            format!("Widget {} doesn't use integrations.", def.kind)
        } else if fitting.is_empty() {
            format!(
                "There's no integration “{which}” you can use. Widget {} takes: {}.",
                def.kind,
                def.integrations.join(", ")
            )
        } else {
            format!(
                "There's no integration “{which}” you can use. Ones that fit: {}.",
                describe(&fitting)
            )
        }));
    };
    if !def.integrations.contains(&found.kind.as_str()) {
        return Err(bad(format!(
            "“{}” is a {} integration; widget {} takes: {}.",
            found.name,
            found.kind,
            def.kind,
            if def.integrations.is_empty() {
                "none".to_string()
            } else {
                def.integrations.join(", ")
            }
        )));
    }
    Ok(found.id.clone())
}

fn require_integration(
    def: &WidgetDef,
    ids: &[String],
    usable: &[store::IntegrationRow],
) -> Result<(), ApiError> {
    if !def.integrations_required || !ids.is_empty() {
        return Ok(());
    }
    let fitting: Vec<&store::IntegrationRow> = usable
        .iter()
        .filter(|i| def.integrations.contains(&i.kind.as_str()))
        .collect();
    Err(bad(if fitting.is_empty() {
        format!(
            "Widget {} needs an integration of kind {}, and there are none you can use yet. Add one first (POST /api/integrations).",
            def.kind,
            def.integrations.join(", ")
        )
    } else {
        format!(
            "Widget {} needs an integration: give \"integrations\" with one of {}.",
            def.kind,
            describe(&fitting)
        )
    }))
}

// --- apps ------------------------------------------------------------------------------------

pub async fn list_apps(State(st): Shared, viewer: Viewer) -> ApiResult<Vec<catalog::App>> {
    if !viewer.signed_in() {
        return Err(forbidden());
    }
    Ok(Json(catalog::apps(&st.pool).await?))
}

/// An app by id or name.
pub async fn find_app(st: &AppState, which: &str) -> Result<catalog::App, ApiError> {
    let apps = catalog::apps(&st.pool).await?;
    apps.iter()
        .find(|a| a.id == which)
        .or_else(|| {
            apps.iter()
                .find(|a| a.name.eq_ignore_ascii_case(which.trim()))
        })
        .cloned()
        .ok_or_else(|| {
            let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
            ApiError(
                axum::http::StatusCode::NOT_FOUND,
                format!(
                    "There's no app “{which}”. Apps: {}.",
                    if names.is_empty() {
                        "none yet".into()
                    } else {
                        names.join(", ")
                    }
                ),
            )
        })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppPatch {
    name: Option<String>,
    description: Option<String>,
    icon_url: Option<String>,
    href: Option<String>,
    ping_url: Option<String>,
}

/// Change some of an app's fields.
pub async fn update_app(
    State(st): Shared,
    viewer: Viewer,
    Path(id): Path<String>,
    Body(p): Body<AppPatch>,
) -> ApiResult<catalog::App> {
    need(&viewer, "app-modify-all")?;
    let a = find_app(&st, &id).await?;
    let input = AppInput {
        name: p.name.unwrap_or(a.name),
        description: p.description.unwrap_or(a.description),
        icon_url: p.icon_url.unwrap_or(a.icon_url),
        href: p.href.unwrap_or(a.href),
        ping_url: p.ping_url.unwrap_or(a.ping_url),
    }
    .validate()
    .map_err(bad)?;
    catalog::update_app(&st.pool, &a.id, &input).await?;
    st.status.wake.notify_one();
    Ok(Json(find_app(&st, &a.id).await?))
}

// --- integrations ----------------------------------------------------------------------------

pub async fn list_integrations(State(st): Shared, viewer: Viewer) -> ApiResult<Vec<Value>> {
    let mut out = Vec::new();
    for i in store::list(&st.pool).await? {
        if let Some(a) = auth::integration_access(&st.pool, &viewer, &i.id).await? {
            out.push(json!({ "id": i.id, "name": i.name, "kind": i.kind, "url": i.url, "externalUrl": i.external_url,
                             "appId": i.app_id, "access": access_name(a) }));
        }
    }
    Ok(Json(out))
}

/// The id of an integration (by id or name) the viewer can see.
pub async fn integration_id(
    st: &AppState,
    viewer: &Viewer,
    which: &str,
) -> Result<String, ApiError> {
    let all = store::list(&st.pool).await?;
    let found = all.iter().find(|i| i.id == which).or_else(|| {
        all.iter()
            .find(|i| i.name.eq_ignore_ascii_case(which.trim()))
    });
    if let Some(i) = found
        && auth::integration_access(&st.pool, viewer, &i.id)
            .await?
            .is_some()
    {
        return Ok(i.id.clone());
    }
    Err(ApiError(
        axum::http::StatusCode::NOT_FOUND,
        format!("There's no integration “{which}” you can see. GET /api/integrations lists them."),
    ))
}

/// An app id from an id or name; empty for none.
pub async fn app_id(st: &AppState, which: Option<&str>) -> Result<Option<String>, ApiError> {
    match which.map(str::trim).filter(|w| !w.is_empty()) {
        None => Ok(None),
        Some(w) => Ok(Some(find_app(st, w).await.map_err(|e| bad(e.1))?.id)),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IntegrationPatch {
    name: Option<String>,
    url: Option<String>,
    external_url: Option<String>,
    /// App id or name; empty for none.
    app: Option<String>,
    /// Secrets to change (kind → value); others keep their saved values.
    #[serde(default)]
    secrets: std::collections::HashMap<String, String>,
    /// Check the connection first, and change nothing if it fails.
    #[serde(default)]
    test: bool,
}

pub async fn update_integration(
    State(st): Shared,
    viewer: Viewer,
    Path(which): Path<String>,
    Body(p): Body<IntegrationPatch>,
) -> ApiResult<Value> {
    let id = integration_id(&st, &viewer, &which).await?;
    if auth::integration_access(&st.pool, &viewer, &id).await? < Some(Access::Full) {
        return Err(forbidden());
    }
    let row = store::row(&st.pool, &id)
        .await?
        .ok_or_else(|| not_found("integration"))?;
    let app = match p.app.as_deref() {
        Some(a) => app_id(&st, Some(a)).await?,
        None => row.app_id.clone(),
    };
    let input = store::IntegrationInput {
        name: p.name.unwrap_or(row.name),
        kind: row.kind,
        url: p.url.unwrap_or(row.url),
        external_url: p.external_url.unwrap_or(row.external_url),
        app_id: app,
        secrets: p.secrets,
    };
    let saved = store::saved_secret_kinds(&st.pool, &id).await?;
    let input = input.validate(&saved).map_err(bad)?;
    if p.test {
        let existing = store::load(&st.pool, &st.secrets, &id)
            .await?
            .ok_or_else(|| not_found("integration"))?;
        let mut secrets = existing.secrets;
        secrets.extend(input.secrets.clone());
        failed_test(try_connect(&st, &input, secrets).await)?;
    }
    store::update(&st.pool, &st.secrets, &id, &input).await?;
    integrations::invalidate(&id);
    Ok(Json(
        json!({ "id": id, "name": input.name, "kind": input.kind, "tested": p.test }),
    ))
}

/// Check a saved integration can be reached.
pub async fn test_saved_integration(
    State(st): Shared,
    viewer: Viewer,
    Path(which): Path<String>,
) -> ApiResult<TestResult> {
    let id = integration_id(&st, &viewer, &which).await?;
    if auth::integration_access(&st.pool, &viewer, &id).await? < Some(Access::Full) {
        return Err(forbidden());
    }
    let i = store::load(&st.pool, &st.secrets, &id)
        .await?
        .ok_or_else(|| not_found("integration"))?;
    let input = store::IntegrationInput {
        name: i.name,
        kind: i.kind,
        url: i.url,
        external_url: i.external_url,
        app_id: None,
        secrets: Default::default(),
    };
    Ok(Json(try_connect(&st, &input, i.secrets).await))
}

pub fn failed_test(r: TestResult) -> Result<(), ApiError> {
    if r.ok {
        return Ok(());
    }
    Err(ApiError(
        axum::http::StatusCode::BAD_GATEWAY,
        format!(
            "The connection test failed: {}. Nothing was saved. Fix the address or secrets, or leave out \"test\": true to save it anyway.",
            r.message.trim_end_matches('.')
        ),
    ))
}

// --- what there is ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct Search {
    q: Option<String>,
}

fn matches(q: &Option<String>, fields: &[&str]) -> bool {
    let Some(q) = q.as_deref().map(str::trim).filter(|q| !q.is_empty()) else {
        return true;
    };
    let q = q.to_lowercase();
    fields.iter().any(|f| f.to_lowercase().contains(&q))
}

fn size(s: (u32, u32)) -> Value {
    json!({ "w": s.0, "h": s.1 })
}

/// Every kind of item, briefly. `?q=` narrows it down.
pub async fn widgets(viewer: Viewer, Query(s): Query<Search>) -> ApiResult<Value> {
    if !viewer.signed_in() {
        return Err(forbidden());
    }
    let list: Vec<Value> = widgets::REGISTRY
        .defs
        .iter()
        .filter(|d| matches(&s.q, &[d.kind, d.name, d.description]))
        .map(|d| {
            json!({
                "kind": d.kind, "name": d.name, "description": d.description,
                "size": size(d.size), "integrations": d.integrations, "integrationsRequired": d.integrations_required,
            })
        })
        .collect();
    Ok(Json(
        json!({ "rowsPerCell": widgets::ROWS_PER_CELL, "widgets": list }),
    ))
}

/// One kind of item in full: options with their types, defaults and choices; sizes; and the
/// integrations the viewer could attach.
pub async fn widget_detail(
    State(st): Shared,
    viewer: Viewer,
    Path(kind): Path<String>,
) -> ApiResult<Value> {
    if !viewer.signed_in() {
        return Err(forbidden());
    }
    let def = widget(&kind).map_err(|e| ApiError(axum::http::StatusCode::NOT_FOUND, e.1))?;
    let mut v = serde_json::to_value(def).unwrap_or_default();
    v["size"] = size(def.size);
    v["minSize"] = size(def.min_size);
    v["rowsPerCell"] = json!(widgets::ROWS_PER_CELL);
    v["valueFormats"] = values::formats();
    let usable = usable_integrations(&st, &viewer).await?;
    v["usableIntegrations"] = json!(
        usable
            .iter()
            .filter(|i| def.integrations.contains(&i.kind.as_str()))
            .map(|i| json!({ "id": i.id, "name": i.name, "kind": i.kind }))
            .collect::<Vec<_>>()
    );
    Ok(Json(v))
}

/// Kinds of service Hearth connects to. `?q=` narrows it down.
pub async fn integration_kinds(viewer: Viewer, Query(s): Query<Search>) -> ApiResult<Vec<Value>> {
    if !viewer.signed_in() {
        return Err(forbidden());
    }
    Ok(Json(
        integrations::creatable()
            .filter(|d| matches(&s.q, &[d.kind, d.name]))
            .map(|d| json!({ "kind": d.kind, "name": d.name, "categories": d.categories, "capabilities": super::pages::capabilities(d.kind) }))
            .collect(),
    ))
}

/// One kind: the secrets it needs, its usual port, and the widgets that show it.
pub async fn integration_kind(viewer: Viewer, Path(kind): Path<String>) -> ApiResult<Value> {
    if !viewer.signed_in() {
        return Err(forbidden());
    }
    let d = integrations::creatable()
        .find(|d| d.kind.eq_ignore_ascii_case(kind.trim()))
        .ok_or_else(|| {
            ApiError(
                axum::http::StatusCode::NOT_FOUND,
                format!(
                    "There's no integration kind “{kind}”. GET /api/integration-kinds lists them."
                ),
            )
        })?;
    let secret = |k: &&str| json!({ "kind": k, "label": integrations::secret_label(k) });
    let shows: HashSet<&str> = widgets::REGISTRY
        .defs
        .iter()
        .filter(|w| w.integrations.contains(&d.kind))
        .map(|w| w.kind)
        .collect();
    let mut shows: Vec<&str> = shows.into_iter().collect();
    shows.sort();
    Ok(Json(json!({
        "kind": d.kind,
        "name": d.name,
        "defaultPort": d.default_port,
        "categories": d.categories,
        "secrets": {
            "oneOfTheseSets": d.secrets.iter().map(|set| set.iter().map(secret).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "optional": d.optional_secrets.iter().map(secret).collect::<Vec<_>>(),
        },
        "capabilities": super::pages::capabilities(d.kind),
        "widgets": shows,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_changes_take_text_and_say_what_exists() {
        let mut c = Map::new();
        c.insert("blur".into(), json!("12"));
        c.insert("disableStatus".into(), json!("yes"));
        c.insert("columnCount".into(), json!(12));
        let a = merge_appearance(Appearance::default(), c).unwrap();
        assert_eq!(
            (a.blur, a.disable_status, a.column_count),
            (Some(12), true, 12)
        );

        // Back to the scene's own glass, from a board that set its own.
        let mut c = Map::new();
        c.insert("glass".into(), json!("scene"));
        c.insert("dim".into(), Value::Null);
        let a = merge_appearance(
            Appearance {
                blur: Some(9),
                glass: Some(40),
                dim: Some(30),
                ..Default::default()
            },
            c,
        )
        .unwrap();
        assert_eq!((a.blur, a.glass, a.dim), (Some(9), None, None));
        let mut c = Map::new();
        c.insert("blur".into(), json!("lots"));
        assert!(
            merge_appearance(Appearance::default(), c)
                .unwrap_err()
                .contains("or null for the scene's own")
        );

        let mut c = Map::new();
        c.insert("font".into(), json!("outfit"));
        assert_eq!(
            merge_appearance(Appearance::default(), c).unwrap().font,
            "outfit"
        );
        let mut c = Map::new();
        c.insert("font".into(), json!("Comic Sans"));
        assert!(
            merge_appearance(Appearance::default(), c)
                .unwrap_err()
                .contains("font is one of: bricolage, outfit")
        );

        let mut c = Map::new();
        c.insert("colour".into(), json!("red"));
        assert!(
            merge_appearance(Appearance::default(), c)
                .unwrap_err()
                .contains("Settings: ")
        );

        let mut c = Map::new();
        c.insert("scene".into(), json!("nowhere"));
        assert!(
            merge_appearance(Appearance::default(), c)
                .unwrap_err()
                .contains("scene is one of")
        );
    }

    #[test]
    fn header_settings_take_their_choices_only() {
        let mut c = Map::new();
        c.insert("headerTitle".into(), json!("compact"));
        c.insert("headerSearch".into(), json!("icon"));
        c.insert("headerAlign".into(), json!("center"));
        c.insert("headerSize".into(), json!("slim"));
        let a = merge_appearance(Appearance::default(), c).unwrap();
        assert_eq!(a.header_size, "slim");
        assert_eq!(
            (
                a.header_title.as_str(),
                a.header_search.as_str(),
                a.header_align.as_str()
            ),
            ("compact", "icon", "center")
        );
        let mut c = Map::new();
        c.insert("headerSearch".into(), json!("floating"));
        assert!(
            merge_appearance(Appearance::default(), c)
                .unwrap_err()
                .contains("headerSearch is one of: bar, icon, hidden")
        );
        // Boards saved before these settings existed get the full header.
        let old: Appearance = serde_json::from_value(json!({ "scene": "tide" })).unwrap();
        assert_eq!(
            (
                old.header_title.as_str(),
                old.header_search.as_str(),
                old.header_align.as_str()
            ),
            ("full", "bar", "left")
        );
        assert_eq!(old.header_size, "normal");
        assert_eq!(old.header_weather, "off");
        assert_eq!(old.header_weather_side, "right");
        // The header weather's options come as an object, or as JSON text from the command line.
        let mut c = Map::new();
        c.insert("headerWeather".into(), json!("forecast"));
        c.insert("headerWeatherOptions".into(), json!(r#"{"location": {"name": "Lisbon", "latitude": 38.72, "longitude": -9.14}, "forecastDayCount": 4}"#));
        let a = merge_appearance(Appearance::default(), c).unwrap();
        assert_eq!(a.header_weather, "forecast");
        assert_eq!(a.header_weather_options["location"]["name"], "Lisbon");
        let mut c = Map::new();
        c.insert("headerWeatherOptions".into(), json!("Lisbon"));
        assert!(
            merge_appearance(Appearance::default(), c)
                .unwrap_err()
                .contains("needs a JSON object")
        );
    }
}
