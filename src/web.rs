use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqlitePool;
use tower_http::compression::CompressionLayer;

use crate::board::{self, AppInput, LayoutSection, SectionInput};
use crate::config::Config;
use crate::settings::{Settings, Store};
use crate::status::Status;
use crate::widgets::{Machine, WeatherCache};
use crate::{assets, auth, integrations, pages, widgets};

pub struct AppState {
    pub pool: SqlitePool,
    pub cfg: Config,
    pub settings: Arc<Store>,
    pub status: Arc<Status>,
    pub client: reqwest::Client,
    pub integrations: integrations::Cache,
    pub weather: WeatherCache,
    pub machine: Machine,
}

pub type Shared = State<Arc<AppState>>;

impl AppState {
    /// Whether this visitor may change the board.
    pub async fn can_edit(&self, headers: &HeaderMap) -> bool {
        self.cfg.password.is_none() || auth::has_session(&self.pool, headers).await
    }

    pub async fn can_view(&self, headers: &HeaderMap) -> bool {
        !self.cfg.private || auth::has_session(&self.pool, headers).await
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    // Changes: need edit rights and the `X-Hearth` header, which a cross-site form can't send.
    let edits = Router::new()
        .route("/api/sections", post(create_section))
        .route("/api/sections/{id}", put(update_section).delete(delete_section))
        .route("/api/apps", post(create_app))
        .route("/api/apps/{id}", get(get_app).put(update_app).delete(delete_app))
        .route("/api/layout", post(save_layout))
        .route("/api/settings", put(save_settings))
        .route("/api/import", post(import))
        .route("/api/example", post(example))
        .route("/api/export", get(export))
        .route("/api/geocode", get(geocode))
        .route("/api/background", post(upload_background).layer(DefaultBodyLimit::max(20 * 1024 * 1024)))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_editor));

    let mut viewing = Router::new()
        .route("/", get(pages::board))
        .route("/settings", get(pages::settings))
        .route("/api/status", get(status))
        .route("/api/weather", get(weather))
        .route("/api/system", get(system))
        .route("/api/integrations/{id}", get(integration))
        .route("/uploads/{name}", get(uploaded));
    if *assets::DEV_RELOAD {
        viewing = viewing.route("/__dev/boot", get(assets::dev_boot));
    }
    let viewing = viewing
        .merge(edits)
        .route_layer(middleware::from_fn_with_state(state.clone(), require_viewer));

    Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/login", get(pages::login).post(pages::do_login))
        .route("/logout", post(pages::logout))
        .route("/assets/{*path}", get(assets::serve))
        .route("/favicon.svg", get(assets::favicon))
        .merge(viewing)
        .fallback(pages::not_found)
        .layer(CompressionLayer::new())
        .with_state(state)
}

async fn require_viewer(State(st): Shared, req: Request, next: Next) -> Response {
    if st.can_view(req.headers()).await {
        return next.run(req).await;
    }
    if req.uri().path().starts_with("/api/") {
        return ApiError(StatusCode::UNAUTHORIZED, "Log in first.".into()).into_response();
    }
    Redirect::to("/login").into_response()
}

async fn require_editor(State(st): Shared, req: Request, next: Next) -> Response {
    if req.headers().get("x-hearth").is_none() {
        return ApiError(StatusCode::FORBIDDEN, "Missing X-Hearth header.".into()).into_response();
    }
    if !st.can_edit(req.headers()).await {
        return ApiError(StatusCode::UNAUTHORIZED, "Log in to change the board.".into()).into_response();
    }
    next.run(req).await
}

// --- errors -----------------------------------------------------------------------------

pub struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        eprintln!("hearth: database error: {e}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "Hearth couldn't read or write its database.".into())
    }
}

fn bad(msg: impl Into<String>) -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, msg.into())
}

fn missing(what: &str) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, format!("That {what} no longer exists. Reload the page."))
}

type ApiResult<T> = Result<Json<T>, ApiError>;

#[derive(Serialize)]
struct Created {
    id: i64,
}

// --- sections and apps ------------------------------------------------------------------

async fn create_section(State(st): Shared, Json(input): Json<SectionInput>) -> ApiResult<Created> {
    let input = input.validate().map_err(bad)?;
    Ok(Json(Created { id: board::create_section(&st.pool, &input).await? }))
}

async fn update_section(State(st): Shared, Path(id): Path<i64>, Json(input): Json<SectionInput>) -> ApiResult<()> {
    let input = input.validate().map_err(bad)?;
    if !board::update_section(&st.pool, id, &input).await? {
        return Err(missing("section"));
    }
    Ok(Json(()))
}

async fn delete_section(State(st): Shared, Path(id): Path<i64>) -> ApiResult<()> {
    board::delete_section(&st.pool, id).await?;
    Ok(Json(()))
}

/// An app for the edit form. The secret never leaves the server; the form only learns
/// whether one is saved.
#[derive(Serialize)]
struct AppForm {
    #[serde(flatten)]
    app: board::App,
    has_secret: bool,
}

async fn get_app(State(st): Shared, Path(id): Path<i64>) -> ApiResult<AppForm> {
    let mut app = board::app(&st.pool, id).await?.ok_or_else(|| missing("app"))?;
    let has_secret = !app.secret.is_empty();
    app.secret.clear();
    Ok(Json(AppForm { app, has_secret }))
}

async fn create_app(State(st): Shared, Json(input): Json<AppInput>) -> ApiResult<Created> {
    let input = input.validate().map_err(bad)?;
    if !board::section_exists(&st.pool, input.section_id).await? {
        return Err(missing("section"));
    }
    let id = board::create_app(&st.pool, &input).await?;
    st.status.wake.notify_one();
    Ok(Json(Created { id }))
}

async fn update_app(State(st): Shared, Path(id): Path<i64>, Json(input): Json<AppInput>) -> ApiResult<()> {
    let input = input.validate().map_err(bad)?;
    if !board::section_exists(&st.pool, input.section_id).await? {
        return Err(missing("section"));
    }
    if !board::update_app(&st.pool, id, &input).await? {
        return Err(missing("app"));
    }
    st.integrations.forget(id);
    st.status.wake.notify_one();
    Ok(Json(()))
}

async fn delete_app(State(st): Shared, Path(id): Path<i64>) -> ApiResult<()> {
    board::delete_app(&st.pool, id).await?;
    st.integrations.forget(id);
    Ok(Json(()))
}

#[derive(Deserialize)]
struct Layout {
    sections: Vec<LayoutSection>,
}

async fn save_layout(State(st): Shared, Json(layout): Json<Layout>) -> ApiResult<()> {
    board::save_layout(&st.pool, &layout.sections).await?;
    Ok(Json(()))
}

// --- settings, backup -------------------------------------------------------------------

async fn save_settings(State(st): Shared, Json(s): Json<Settings>) -> ApiResult<Settings> {
    let saved = st.settings.save(s).await?;
    st.status.wake.notify_one();
    Ok(Json((*saved).clone()))
}

async fn export(State(st): Shared) -> Result<Response, ApiError> {
    let settings = serde_json::to_value(&*st.settings.get()).unwrap_or_default();
    let backup = board::export(&st.pool, settings).await?;
    let body = serde_json::to_string_pretty(&backup).unwrap_or_default();
    Ok((
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CONTENT_DISPOSITION, "attachment; filename=\"hearth-board.json\""),
        ],
        body,
    )
        .into_response())
}

async fn import(State(st): Shared, Json(backup): Json<board::Backup>) -> ApiResult<()> {
    let settings = backup.settings.clone();
    board::import(&st.pool, backup).await.map_err(bad)?;
    if let Ok(s) = serde_json::from_value::<Settings>(settings) {
        st.settings.save(s).await?;
    }
    st.status.wake.notify_one();
    Ok(Json(()))
}

async fn example(State(st): Shared) -> ApiResult<()> {
    if !board::sections(&st.pool).await?.is_empty() {
        return Err(bad("The board already has sections."));
    }
    board::import(&st.pool, board::example()).await.map_err(bad)?;
    Ok(Json(()))
}

const IMAGE_TYPES: &[(&str, &str)] = &[
    ("image/jpeg", "jpg"),
    ("image/png", "png"),
    ("image/webp", "webp"),
    ("image/avif", "avif"),
    ("image/gif", "gif"),
];

async fn upload_background(State(st): Shared, mut form: Multipart) -> ApiResult<Settings> {
    let field = form
        .next_field()
        .await
        .map_err(|_| bad("The upload was cut short. Try again."))?
        .ok_or_else(|| bad("Choose an image to upload."))?;
    let ext = field
        .content_type()
        .and_then(|ct| IMAGE_TYPES.iter().find(|(t, _)| *t == ct))
        .map(|(_, e)| *e)
        .ok_or_else(|| bad("Use a JPEG, PNG, WebP, AVIF or GIF image."))?;
    let bytes = field.bytes().await.map_err(|_| bad("The image is larger than 20 MB."))?;
    let dir = st.cfg.data_dir.join("uploads");
    tokio::fs::create_dir_all(&dir).await.map_err(io_err)?;
    // One background at a time: remove any earlier upload with a different extension.
    for (_, e) in IMAGE_TYPES {
        let _ = tokio::fs::remove_file(dir.join(format!("background.{e}"))).await;
    }
    tokio::fs::write(dir.join(format!("background.{ext}")), &bytes).await.map_err(io_err)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut s = (*st.settings.get()).clone();
    s.scene = "custom".into();
    s.custom_background = format!("/uploads/background.{ext}?v={stamp}");
    Ok(Json((*st.settings.save(s).await?).clone()))
}

fn io_err(e: std::io::Error) -> ApiError {
    eprintln!("hearth: upload failed: {e}");
    ApiError(StatusCode::INTERNAL_SERVER_ERROR, "Hearth couldn't save the image to its data folder.".into())
}

async fn uploaded(State(st): Shared, Path(name): Path<String>) -> Response {
    let Some((_, ct)) = name
        .strip_prefix("background.")
        .and_then(|ext| IMAGE_TYPES.iter().find(|(_, e)| *e == ext))
        .map(|(ct, e)| (e, *ct))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(st.cfg.data_dir.join("uploads").join(&name)).await {
        Ok(bytes) => (
            [(header::CONTENT_TYPE, ct), (header::CACHE_CONTROL, "public, max-age=31536000, immutable")],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

// --- live data --------------------------------------------------------------------------

async fn status(State(st): Shared) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(st.status.snapshot())).into_response()
}

async fn integration(State(st): Shared, Path(id): Path<i64>) -> ApiResult<integrations::Reading> {
    let app = board::app(&st.pool, id).await?.ok_or_else(|| missing("app"))?;
    if app.integration.is_empty() {
        return Err(bad("This app has no integration."));
    }
    Ok(Json(st.integrations.read(&st.client, &app).await))
}

async fn weather(State(st): Shared) -> ApiResult<widgets::Weather> {
    let s = st.settings.get();
    if !s.weather_ready() {
        return Err(bad("Choose a place for the weather in Settings."));
    }
    st.weather
        .get(&st.client, &s)
        .await
        .map(Json)
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))
}

async fn system(State(st): Shared) -> ApiResult<widgets::Resources> {
    st.machine
        .read(&st.settings.get().disk_path)
        .map(Json)
        .ok_or_else(|| bad("Hearth can't read this machine's resources."))
}

#[derive(Deserialize)]
struct GeoQuery {
    q: String,
}

async fn geocode(State(st): Shared, Query(q): Query<GeoQuery>) -> ApiResult<Vec<widgets::Place>> {
    let q = q.q.trim();
    if q.chars().count() < 2 {
        return Ok(Json(Vec::new()));
    }
    widgets::geocode(&st.client, q)
        .await
        .map(Json)
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e))
}
