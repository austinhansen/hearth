//! Server-rendered pages. Handlers build view models with every string ready, so the
//! templates only lay things out.

use std::sync::Arc;

use askama::Template;
use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use serde::Deserialize;

use crate::board::{self, is_icon_slug};
use crate::integrations::{self, KINDS, Kind};
use crate::scenes::{self, SCENES, Scene};
use crate::settings::{SEARCH_ENGINES, SearchEngine, Settings};
use crate::web::Shared;
use crate::{assets, auth};

/// What every page needs: assets, the scene, and the glass settings.
pub struct Layout {
    pub v: &'static str,
    pub title: String,
    pub scene: &'static Scene,
    pub scene_markup: &'static str,
    pub custom_background: String,
    /// The glass sliders and scene colours as CSS custom properties.
    pub vars: String,
    pub dev_reload: bool,
}

fn layout(s: &Settings) -> Layout {
    let scene = if s.scene == "custom" { &scenes::CUSTOM } else { scenes::get(&s.scene).unwrap_or(&SCENES[0]) };
    Layout {
        v: assets::VERSION.as_str(),
        title: s.title.clone(),
        scene,
        scene_markup: scenes::markup(scene.id),
        // Escaped for use inside CSS `url("…")`.
        custom_background: s
            .custom_background
            .chars()
            .map(|c| match c {
                '"' | '\'' | '(' | ')' | '\\' | ' ' | '<' | '>' => format!("%{:02X}", c as u32),
                c => c.to_string(),
            })
            .collect(),
        vars: format!(
            "--tint:{};--shade:{};--accent:{};--ink:{};--base:{};--blur:{}px;--glass:{};--dim:{}",
            scene.tint,
            scene.shadow,
            scene.accent,
            scene.ink,
            scene.base,
            s.blur,
            f64::from(s.glass) / 100.0,
            f64::from(s.dim) / 100.0,
        ),
        dev_reload: *assets::DEV_RELOAD,
    }
}

fn render(t: &impl Template) -> Response {
    match t.render() {
        Ok(html) => Html(html).into_response(),
        Err(e) => {
            eprintln!("hearth: template error: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, "Hearth couldn't draw this page.").into_response()
        }
    }
}

// --- board ------------------------------------------------------------------------------

pub struct AppView {
    pub id: i64,
    pub name: String,
    pub url: String,
    pub description: String,
    /// The icon to try first, and a fallback (PNG of the same dashboard icon).
    pub icon: Option<String>,
    pub icon_fallback: String,
    pub initial: String,
    /// Hue for the monogram shown when there's no icon.
    pub hue: u32,
    pub ping: bool,
    pub integration: bool,
}

pub struct SectionView {
    pub id: i64,
    pub name: String,
    pub bookmarks: bool,
    pub wide: bool,
    pub apps: Vec<AppView>,
}

const ICON_CDN: &str = "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons";

/// A dashboard icon name becomes CDN addresses; a full address is used as is.
pub fn icon_urls(icon: &str) -> (Option<String>, String) {
    if icon.is_empty() {
        return (None, String::new());
    }
    if !is_icon_slug(icon) {
        return (Some(icon.to_string()), String::new());
    }
    let slug = icon.trim_end_matches(".svg").trim_end_matches(".png").trim_end_matches(".webp");
    (Some(format!("{ICON_CDN}/svg/{slug}.svg")), format!("{ICON_CDN}/png/{slug}.png"))
}

fn hue(name: &str) -> u32 {
    name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b))) % 360
}

#[derive(Template)]
#[template(path = "board.html")]
pub struct BoardPage {
    pub l: Layout,
    pub s: Arc<Settings>,
    pub sections: Vec<SectionView>,
    pub can_edit: bool,
    /// A password is set and this visitor isn't logged in.
    pub can_log_in: bool,
    pub logged_in: bool,
    pub kinds: &'static [Kind],
    pub search_template: String,
    pub new_tab: bool,
}

pub async fn board(State(st): Shared, headers: HeaderMap) -> Response {
    let (sections, apps) = match tokio::try_join!(board::sections(&st.pool), board::apps(&st.pool)) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("hearth: can't read the board: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Hearth couldn't read its database.").into_response();
        }
    };
    let s = st.settings.get();
    let can_edit = st.can_edit(&headers).await;
    let logged_in = st.cfg.password.is_some() && auth::has_session(&st.pool, &headers).await;
    let sections = sections
        .into_iter()
        .map(|sec| SectionView {
            apps: apps
                .iter()
                .filter(|a| a.section_id == sec.id)
                .map(|a| {
                    let (icon, icon_fallback) = icon_urls(&a.icon);
                    AppView {
                        id: a.id,
                        name: a.name.clone(),
                        url: a.url.clone(),
                        description: a.description.clone(),
                        icon,
                        icon_fallback,
                        initial: a.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(),
                        hue: hue(&a.name),
                        ping: a.check_url().is_some(),
                        integration: !a.integration.is_empty() && integrations::kind(&a.integration).is_some(),
                    }
                })
                .collect(),
            id: sec.id,
            name: sec.name,
            bookmarks: sec.kind == "bookmarks",
            wide: sec.wide,
        })
        .collect();
    render(&BoardPage {
        l: layout(&s),
        search_template: s.search_template().to_string(),
        new_tab: s.new_tab,
        s,
        sections,
        can_edit,
        can_log_in: st.cfg.password.is_some() && !logged_in,
        logged_in,
        kinds: KINDS,
    })
}

// --- settings ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "settings.html")]
pub struct SettingsPage {
    pub l: Layout,
    pub s: Arc<Settings>,
    pub scenes: &'static [Scene],
    pub engines: &'static [SearchEngine],
}

pub async fn settings(State(st): Shared, headers: HeaderMap) -> Response {
    if !st.can_edit(&headers).await {
        return Redirect::to("/login").into_response();
    }
    let s = st.settings.get();
    render(&SettingsPage {
        l: layout(&s),
        s,
        scenes: SCENES,
        engines: SEARCH_ENGINES,
    })
}

// --- login ------------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "login.html")]
pub struct LoginPage {
    pub l: Layout,
    pub error: bool,
}

pub async fn login(State(st): Shared) -> Response {
    if st.cfg.password.is_none() {
        return Redirect::to("/").into_response();
    }
    render(&LoginPage { l: layout(&st.settings.get()), error: false })
}

#[derive(Deserialize)]
pub struct LoginForm {
    password: String,
}

pub async fn do_login(State(st): Shared, Form(f): Form<LoginForm>) -> Response {
    let Some(password) = &st.cfg.password else {
        return Redirect::to("/").into_response();
    };
    if !auth::ct_eq(f.password.as_bytes(), password.as_bytes()) {
        // Slow down guessing.
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        let mut res = render(&LoginPage { l: layout(&st.settings.get()), error: true });
        *res.status_mut() = StatusCode::UNAUTHORIZED;
        return res;
    }
    match auth::create_session(&st.pool).await {
        Ok(token) => ([(header::SET_COOKIE, auth::set_cookie(&token))], Redirect::to("/")).into_response(),
        Err(e) => {
            eprintln!("hearth: can't start a session: {e}");
            (StatusCode::INTERNAL_SERVER_ERROR, "Hearth couldn't log you in.").into_response()
        }
    }
}

pub async fn logout(State(st): Shared, headers: HeaderMap) -> Response {
    auth::end_session(&st.pool, &headers).await;
    ([(header::SET_COOKIE, auth::clear_cookie())], Redirect::to("/")).into_response()
}

pub async fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "Not found").into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_names_become_cdn_urls() {
        let (svg, png) = icon_urls("jellyfin");
        assert_eq!(svg.unwrap(), format!("{ICON_CDN}/svg/jellyfin.svg"));
        assert_eq!(png, format!("{ICON_CDN}/png/jellyfin.png"));
        let (url, fb) = icon_urls("https://example.com/i.png");
        assert_eq!(url.unwrap(), "https://example.com/i.png");
        assert!(fb.is_empty());
    }
}
