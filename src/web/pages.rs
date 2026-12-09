//! Server-rendered page shells. The board and the Manage area are drawn in the browser from
//! the JSON each page embeds; the server decides what this viewer may see.

use askama::Template;
use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::board_api::usable_integrations;
use super::manage_api::load_server_settings;
use super::{AppState, Shared};
use crate::auth::{self, Viewer};
use crate::boards::{self, Appearance, BoardRow};
use crate::integrations::{self, store};
use crate::permissions::{Access, GROUP_PERMISSIONS};
use crate::scenes::{self, SCENES, Scene};
use crate::{assets, catalog, fonts, people, widgets};

/// What every page needs: assets, the scene, and the glass settings.
pub struct Layout {
    pub v: &'static str,
    pub title: String,
    pub favicon: String,
    pub scene: &'static Scene,
    pub scene_markup: &'static str,
    pub font: &'static fonts::Font,
    pub custom_background: String,
    pub vars: String,
    pub custom_css: String,
    pub dev_reload: bool,
}

pub fn layout(title: String, a: &Appearance) -> Layout {
    let scene = match a.scene.as_str() {
        "custom" => &scenes::CUSTOM,
        scenes::RANDOM => scenes::pick(&a.shuffle_group, a.shuffle_minutes, scenes::now_ms()),
        id => scenes::get(id).unwrap_or(&SCENES[0]),
    };
    let font = fonts::or_default(&a.font);
    let accent = if a.accent.is_empty() {
        scene.accent.to_string()
    } else {
        a.accent.clone()
    };
    Layout {
        v: assets::VERSION.as_str(),
        title,
        favicon: if a.favicon_image_url.is_empty() {
            "/favicon.svg".into()
        } else {
            a.favicon_image_url.clone()
        },
        scene,
        scene_markup: scenes::markup(scene.id),
        font,
        // Escaped for use inside CSS `url("…")`.
        custom_background: a
            .background_image_url
            .chars()
            .map(|c| match c {
                '"' | '\'' | '(' | ')' | '\\' | ' ' | '<' | '>' => format!("%{:02X}", c as u32),
                c => c.to_string(),
            })
            .collect(),
        vars: format!(
            "--tint:{};--shade:{};--accent:{};--ink:{};--base:{};--blur:{}px;--glass:{};--dim:{};--frost:{};--item-radius:{}px;--display:{};--fig:{}",
            scene.tint,
            scene.shadow,
            accent,
            scene.ink,
            scene.base,
            a.blur.unwrap_or(scene.glass.blur),
            f64::from(a.glass.unwrap_or(scene.glass.glass)) / 100.0,
            f64::from(a.dim.unwrap_or(scene.glass.dim)) / 100.0,
            f64::from(scene.glass.frost) / 100.0,
            a.radius_px(),
            font.family,
            font.figure_width.unwrap_or("auto"),
        ),
        custom_css: a.custom_css.clone(),
        dev_reload: *assets::DEV_RELOAD,
    }
}

fn render(t: &impl Template) -> Response {
    match t.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => {
            eprintln!("hearth: template error: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Hearth couldn't draw this page.",
            )
                .into_response()
        }
    }
}

/// A scene's default glass, for the Appearance settings and the API.
pub fn glass_json(g: scenes::Glass) -> Value {
    json!({ "blur": g.blur, "glass": g.glass, "dim": g.dim, "frost": g.frost })
}

/// JSON for a `<script type="application/json">`: `</` can't end the script early.
fn embed<T: Serialize>(t: &T) -> String {
    serde_json::to_string(t)
        .unwrap_or_else(|_| "null".into())
        .replace("</", "<\\/")
}

/// The appearance pages outside a board use: the home board's.
async fn home_appearance(st: &AppState) -> Appearance {
    match load_server_settings(&st.pool).await.home_board_id {
        Some(id) => boards::by_id(&st.pool, &id)
            .await
            .ok()
            .flatten()
            .map(|b| b.appearance())
            .unwrap_or_default(),
        None => Appearance::default(),
    }
}

/// Facts about the viewer every page script uses.
pub fn viewer_json(v: &Viewer) -> Value {
    json!({
        "signedIn": v.signed_in(),
        "id": v.id(),
        "name": v.name(),
        "isAdmin": v.is_admin(),
        "permissions": v.perms,
    })
}

// --- home ----------------------------------------------------------------------------------

/// `/`: the viewer's home board, the server's, or the first board they can see.
pub async fn home(State(st): Shared, viewer: Viewer) -> Response {
    if people::user_count(&st.pool).await.unwrap_or(0) == 0 {
        return Redirect::to("/init").into_response();
    }
    let mut candidates = Vec::new();
    if let Some(b) = viewer.user.as_ref().and_then(|u| u.home_board_id.clone()) {
        candidates.push(b);
    }
    if let Some(b) = load_server_settings(&st.pool).await.home_board_id {
        candidates.push(b);
    }
    let all = boards::list(&st.pool).await.unwrap_or_default();
    candidates.extend(all.iter().map(|b| b.id.clone()));
    for id in candidates {
        let Some(b) = all.iter().find(|b| b.id == id) else {
            continue;
        };
        if auth::board_access(
            &st.pool,
            &viewer,
            &b.id,
            b.is_public,
            b.creator_id.as_deref(),
        )
        .await
        .ok()
        .flatten()
        .is_some()
        {
            return Redirect::to(&format!("/boards/{}", b.name)).into_response();
        }
    }
    if !viewer.signed_in() {
        return Redirect::to("/login").into_response();
    }
    Redirect::to("/manage/boards").into_response()
}

// --- first run and login -------------------------------------------------------------------

#[derive(Template)]
#[template(path = "init.html")]
pub struct InitPage {
    pub l: Layout,
}

pub async fn init(State(st): Shared) -> Response {
    if people::user_count(&st.pool).await.unwrap_or(1) > 0 {
        return Redirect::to("/").into_response();
    }
    render(&InitPage {
        l: layout("Welcome to Hearth".into(), &Appearance::default()),
    })
}

#[derive(Template)]
#[template(path = "login.html")]
pub struct LoginPage {
    pub l: Layout,
    pub error: bool,
}

pub async fn login(State(st): Shared, viewer: Viewer) -> Response {
    if viewer.signed_in() {
        return Redirect::to("/").into_response();
    }
    render(&LoginPage {
        l: layout("Log in".into(), &home_appearance(&st).await),
        error: false,
    })
}

#[derive(Deserialize)]
pub struct LoginForm {
    name: String,
    password: String,
}

pub async fn do_login(State(st): Shared, Form(f): Form<LoginForm>) -> Response {
    let found = people::for_login(&st.pool, &f.name).await.ok().flatten();
    let ok = match &found {
        Some((_, hash)) => auth::verify_password(&f.password, hash),
        None => {
            // Same work either way, so a wrong name can't be told from a wrong password.
            let _ = auth::verify_password(&f.password, &auth::DUMMY_HASH);
            false
        }
    };
    let Some((user, _)) = found.filter(|_| ok) else {
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        let mut res = render(&LoginPage {
            l: layout("Log in".into(), &home_appearance(&st).await),
            error: true,
        });
        *res.status_mut() = StatusCode::UNAUTHORIZED;
        return res;
    };
    match auth::create_session(&st.pool, &user.id).await {
        Ok(token) => (
            [(header::SET_COOKIE, auth::set_cookie(&token))],
            Redirect::to("/"),
        )
            .into_response(),
        Err(e) => {
            eprintln!("hearth: can't start a session: {e}");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Hearth couldn't log you in.",
            )
                .into_response()
        }
    }
}

pub async fn logout(State(st): Shared, headers: HeaderMap) -> Response {
    auth::end_session(&st.pool, &headers).await;
    (
        [(header::SET_COOKIE, auth::clear_cookie())],
        Redirect::to("/"),
    )
        .into_response()
}

// --- boards --------------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "board.html")]
pub struct BoardPage {
    pub l: Layout,
    pub data: String,
}

pub async fn board_with_access(
    st: &AppState,
    viewer: &Viewer,
    name: &str,
) -> Option<(BoardRow, Access)> {
    let b = boards::by_name(&st.pool, name).await.ok().flatten()?;
    let a = auth::board_access(
        &st.pool,
        viewer,
        &b.id,
        b.is_public,
        b.creator_id.as_deref(),
    )
    .await
    .ok()
    .flatten()?;
    Some((b, a))
}

pub fn access_name(a: Access) -> &'static str {
    match a {
        Access::View => "view",
        Access::Modify => "modify",
        Access::Full => "full",
    }
}

/// Integration kinds' names and icons, for labels.
fn integration_defs() -> Value {
    Value::Object(
        integrations::defs::DEFS
            .iter()
            .map(|d| {
                (
                    d.kind.to_string(),
                    json!({ "name": d.name, "icon": d.icon }),
                )
            })
            .collect(),
    )
}

pub async fn board(State(st): Shared, viewer: Viewer, Path(name): Path<String>) -> Response {
    let Some((b, access)) = board_with_access(&st, &viewer, &name).await else {
        if !viewer.signed_in() {
            return Redirect::to("/login").into_response();
        }
        return not_found().await;
    };
    let a = b.appearance();
    let data = match board_data(&st, &viewer, &b, access).await {
        Ok(d) => d,
        Err(e) => {
            eprintln!("hearth: can't read board {}: {e}", b.name);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Hearth couldn't read this board.",
            )
                .into_response();
        }
    };
    let title = if a.page_title.is_empty() {
        b.name.clone()
    } else {
        a.page_title.clone()
    };
    let meta = if a.meta_title.is_empty() {
        title
    } else {
        a.meta_title.clone()
    };
    render(&BoardPage {
        l: layout(meta, &a),
        data: embed(&data),
    })
}

/// Everything about a board this viewer may know: the board page's data, and what
/// `GET /api/boards/{id}` answers.
pub async fn board_data(
    st: &AppState,
    viewer: &Viewer,
    b: &BoardRow,
    access: Access,
) -> Result<Value, sqlx::Error> {
    let viewer = viewer.clone();
    let a = b.appearance();
    let content = boards::content(&st.pool, &b.id).await?;
    let mut apps = catalog::apps(&st.pool).await.unwrap_or_default();
    // Visitors who aren't signed in only learn about the apps placed on this board.
    if !viewer.signed_in() {
        let used: std::collections::HashSet<String> = content
            .items
            .iter()
            .flat_map(|i| {
                let one = i.options["appId"].as_str().map(str::to_string);
                let many = i.options["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str().map(str::to_string));
                one.into_iter().chain(many)
            })
            .collect();
        apps.retain(|a| used.contains(&a.id));
    }
    let can_modify = access >= Access::Modify;
    // The integrations attached to items here, by name, so labels show even for viewers
    // who can't use them; editors also get every integration they may attach.
    let all_integrations = store::list(&st.pool).await.unwrap_or_default();
    let usable: Vec<String> = if can_modify {
        usable_integrations(st, &viewer)
            .await
            .unwrap_or_default()
            .into_iter()
            .map(|i| i.id)
            .collect()
    } else {
        Vec::new()
    };
    let used: std::collections::HashSet<&String> = content
        .items
        .iter()
        .flat_map(|i| i.integration_ids.iter())
        .collect();
    let integrations: Vec<Value> = all_integrations
        .iter()
        .filter(|i| used.contains(&i.id) || usable.contains(&i.id))
        .map(|i| json!({ "id": i.id, "name": i.name, "kind": i.kind, "usable": usable.contains(&i.id) }))
        .collect();
    let settings = load_server_settings(&st.pool).await;
    let engines = catalog::search_engines(&st.pool).await.unwrap_or_default();
    Ok(json!({
        "board": { "id": b.id, "name": b.name, "isPublic": b.is_public, "appearance": a },
        "access": access_name(access),
        "content": content,
        "apps": apps,
        "integrations": integrations,
        "integrationDefs": integration_defs(),
        "widgets": if can_modify { serde_json::to_value(&widgets::REGISTRY.defs).unwrap_or_default() } else {
            // Viewers only need the definitions of widgets on this board.
            let kinds: std::collections::HashSet<&str> = content.items.iter().map(|i| i.kind.as_str()).collect();
            serde_json::to_value(widgets::REGISTRY.defs.iter().filter(|d| kinds.contains(d.kind)).collect::<Vec<_>>()).unwrap_or_default()
        },
        "searchEngines": engines,
        "defaultSearchEngineId": settings.default_search_engine_id,
        "openSearchInNewTab": settings.open_search_in_new_tab,
        "viewer": viewer_json(&viewer),
    }))
}

#[derive(Template)]
#[template(path = "manage.html")]
pub struct ManagePage {
    pub l: Layout,
    pub data: String,
}

pub async fn board_settings(
    State(st): Shared,
    viewer: Viewer,
    Path(name): Path<String>,
) -> Response {
    let Some((b, access)) = board_with_access(&st, &viewer, &name).await else {
        return not_found().await;
    };
    if access < Access::Modify {
        return Redirect::to(&format!("/boards/{}", b.name)).into_response();
    }
    let a = b.appearance();
    let data = json!({
        "page": "board-settings",
        "board": { "id": b.id, "name": b.name, "isPublic": b.is_public, "appearance": a, "access": access_name(access) },
        "scenes": SCENES.iter().map(|s| json!({ "id": s.id, "label": s.label, "group": s.group, "tint": s.tint, "shadow": s.shadow, "accent": s.accent, "ink": s.ink, "base": s.base, "glass": glass_json(s.glass), "markup": scenes::markup(s.id) })).collect::<Vec<_>>(),
        "customGlass": glass_json(scenes::CUSTOM.glass),
        "headerWeatherOptions": crate::widgets::kinds::weather::header_options(),
        "fonts": fonts::FONTS.iter().map(|f| json!({ "id": f.id, "label": f.label, "family": f.family, "figureWidth": f.figure_width.unwrap_or("auto") })).collect::<Vec<_>>(),
        "users": if access == Access::Full { serde_json::to_value(people::users(&st.pool).await.unwrap_or_default()).unwrap_or_default() } else { json!([]) },
        "groups": if access == Access::Full { serde_json::to_value(people::groups(&st.pool).await.unwrap_or_default()).unwrap_or_default() } else { json!([]) },
        "viewer": viewer_json(&viewer),
    });
    render(&ManagePage {
        l: layout(format!("{} settings", b.name), &a),
        data: embed(&data),
    })
}

// --- manage --------------------------------------------------------------------------------

pub async fn manage(State(st): Shared, viewer: Viewer, section: Option<Path<String>>) -> Response {
    if !viewer.signed_in() {
        return Redirect::to("/login").into_response();
    }
    let section = section.map(|Path(s)| s).unwrap_or_default();
    let mut parts = section.splitn(2, '/');
    let page = parts.next().unwrap_or("").to_string();
    let sub = parts.next().unwrap_or("").to_string();
    let mut data = manage_data(&st, &viewer).await;
    let d = data.as_object_mut().unwrap();
    d.insert(
        "page".into(),
        json!(if page.is_empty() {
            "overview"
        } else {
            page.as_str()
        }),
    );
    d.insert("sub".into(), json!(sub));
    let a = home_appearance(&st).await;
    render(&ManagePage {
        l: layout("Manage".into(), &a),
        data: embed(&data),
    })
}

/// The Manage area's data for this viewer: boards, apps, integrations (and the kinds that can
/// be added), search engines, settings, and for administrators users and groups. Also what
/// `GET /api/manage` answers.
pub async fn manage_data(st: &AppState, viewer: &Viewer) -> Value {
    let viewer = viewer.clone();
    let pool = &st.pool;
    let mut data = json!({ "viewer": viewer_json(&viewer) });
    let d = data.as_object_mut().unwrap();

    // Boards the viewer can see, with their access.
    let mut visible_boards = Vec::new();
    for b in boards::list(pool).await.unwrap_or_default() {
        if let Some(a) =
            auth::board_access(pool, &viewer, &b.id, b.is_public, b.creator_id.as_deref())
                .await
                .ok()
                .flatten()
        {
            visible_boards.push(json!({ "id": b.id, "name": b.name, "isPublic": b.is_public, "access": access_name(a), "appearance": b.appearance() }));
        }
    }
    let settings = load_server_settings(pool).await;
    d.insert("boards".into(), json!(visible_boards));
    d.insert("homeBoardId".into(), json!(settings.home_board_id));
    d.insert(
        "apps".into(),
        json!(catalog::apps(pool).await.unwrap_or_default()),
    );
    let mut integ = Vec::new();
    for i in store::list(pool).await.unwrap_or_default() {
        if let Some(a) = auth::integration_access(pool, &viewer, &i.id)
            .await
            .ok()
            .flatten()
        {
            integ.push(json!({ "id": i.id, "name": i.name, "kind": i.kind, "url": i.url, "appId": i.app_id, "access": access_name(a) }));
        }
    }
    d.insert("integrations".into(), json!(integ));
    d.insert(
        "integrationDefs".into(),
        json!(integrations::creatable().map(|d| json!({
            "kind": d.kind, "name": d.name, "icon": d.icon, "categories": d.categories, "defaultPort": d.default_port,
            "secrets": d.secrets, "optionalSecrets": d.optional_secrets,
            "capabilities": capabilities(d.kind),
        })).collect::<Vec<_>>()),
    );
    d.insert(
        "secretKinds".into(),
        json!(integrations::defs::DEFS.iter().flat_map(|d| d.secrets.iter().flat_map(|s| s.iter())).chain(integrations::defs::DEFS.iter().flat_map(|d| d.optional_secrets.iter())).map(|k| (k.to_string(), json!({ "label": integrations::secret_label(k), "public": integrations::secret_is_public(k), "multiline": integrations::secret_is_multiline(k) }))).collect::<serde_json::Map<_, _>>()),
    );
    d.insert(
        "searchEngines".into(),
        json!(catalog::search_engines(pool).await.unwrap_or_default()),
    );
    d.insert("serverSettings".into(), json!(settings));
    d.insert("widgetCount".into(), json!(widgets::REGISTRY.defs.len()));
    d.insert(
        "searchableKinds".into(),
        json!(
            integrations::REGISTRY
                .media_search
                .keys()
                .collect::<Vec<_>>()
        ),
    );
    if viewer.is_admin() {
        let users = people::users(pool).await.unwrap_or_default();
        let mut groups = Vec::new();
        for g in people::groups(pool).await.unwrap_or_default() {
            if let Ok(Some(detail)) = people::group(pool, &g.id).await {
                groups.push(detail);
            }
        }
        d.insert("users".into(), json!(users));
        d.insert("groups".into(), json!(groups));
        d.insert(
            "permissionCatalogue".into(),
            json!(GROUP_PERMISSIONS.iter().map(|(g, ps)| json!({ "group": g, "permissions": ps.iter().map(|(k, l)| json!({ "key": k, "label": l })).collect::<Vec<_>>() })).collect::<Vec<_>>()),
        );
    }
    data
}

/// Which capabilities an integration kind has, for the integrations list.
pub fn capabilities(kind: &str) -> Vec<&'static str> {
    let r = &*integrations::REGISTRY;
    let mut out = Vec::new();
    macro_rules! has {
        ($field:ident, $label:expr) => {
            if r.$field.contains_key(kind) {
                out.push($label);
            }
        };
    }
    has!(calendar, "calendar");
    has!(downloads, "downloads");
    has!(dns_summary, "DNS blocking");
    has!(media_sessions, "now playing");
    has!(media_requests, "requests");
    has!(media_search, "search");
    has!(media_releases, "releases");
    has!(organizer_missing, "missing media");
    has!(indexers, "indexers");
    has!(health_system, "system health");
    has!(health_cluster, "cluster health");
    has!(notifications, "notifications");
    has!(smart_home_state, "smart home");
    has!(network_controller, "network");
    has!(firewall, "firewall");
    has!(transcoding, "transcoding");
    has!(ups, "UPS");
    has!(vpn, "VPN");
    has!(stats, "stats");
    if r.extra.keys().any(|(k, _)| *k == kind) {
        out.push("dedicated widget");
    }
    out
}

pub async fn profile(State(st): Shared, viewer: Viewer) -> Response {
    if !viewer.signed_in() {
        return Redirect::to("/login").into_response();
    }
    let mut boards_json = Vec::new();
    for b in boards::list(&st.pool).await.unwrap_or_default() {
        if auth::board_access(
            &st.pool,
            &viewer,
            &b.id,
            b.is_public,
            b.creator_id.as_deref(),
        )
        .await
        .ok()
        .flatten()
        .is_some()
        {
            boards_json.push(json!({ "id": b.id, "name": b.name }));
        }
    }
    let data = json!({ "page": "profile", "viewer": viewer_json(&viewer), "user": viewer.user, "boards": boards_json });
    render(&ManagePage {
        l: layout("Your profile".into(), &home_appearance(&st).await),
        data: embed(&data),
    })
}

pub async fn not_found() -> Response {
    (StatusCode::NOT_FOUND, Html("<!doctype html><title>Not found</title><p style=\"font:16px system-ui;padding:2rem\">There's nothing here. <a href=\"/\">Go to your board</a>.</p>")).into_response()
}
