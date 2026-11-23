//! HTTP: shared state, routes, guards and errors.

pub mod api;
pub mod board_api;
pub mod manage_api;
pub mod pages;

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde_json::json;
use sqlx::SqlitePool;
use tower_http::compression::CompressionLayer;

use crate::auth::Viewer;
use crate::config::Config;
use crate::crypto::SecretBox;
use crate::status::Status;
use crate::{assets, system};

pub struct AppState {
    pub pool: SqlitePool,
    pub cfg: Config,
    pub secrets: SecretBox,
    pub status: Arc<Status>,
    pub client: reqwest::Client,
    pub machine: system::Machine,
}

pub type Shared = State<Arc<AppState>>;

pub fn router(state: Arc<AppState>) -> Router {
    // Changes need the `X-Hearth` header, which a cross-site form can't send.
    let changes = Router::new()
        .route("/api/init", post(manage_api::init))
        .route("/api/profile", put(manage_api::update_profile))
        .route("/api/profile/password", put(manage_api::change_own_password))
        // catalogue
        .route("/api/apps", post(manage_api::create_app))
        .route("/api/apps/{id}", put(manage_api::update_app).delete(manage_api::delete_app))
        .route("/api/integrations", post(manage_api::create_integration))
        .route("/api/integrations/test", post(manage_api::test_integration))
        .route(
            "/api/integrations/{id}",
            get(manage_api::get_integration).put(manage_api::update_integration).delete(manage_api::delete_integration),
        )
        .route(
            "/api/integrations/{id}/permissions",
            get(manage_api::integration_grants).put(manage_api::set_integration_grants),
        )
        .route("/api/search-engines", post(manage_api::create_search_engine))
        .route(
            "/api/search-engines/{id}",
            put(manage_api::update_search_engine).delete(manage_api::delete_search_engine),
        )
        // boards
        .route("/api/boards", post(board_api::create))
        .route("/api/boards/{id}", axum::routing::delete(board_api::delete))
        .route("/api/boards/{id}/duplicate", post(board_api::duplicate))
        .route("/api/boards/{id}/name", put(board_api::rename))
        .route("/api/boards/{id}/visibility", put(board_api::set_visibility))
        .route("/api/boards/{id}/appearance", put(board_api::save_appearance))
        .route("/api/boards/{id}/content", put(board_api::save_content))
        .route("/api/boards/{id}/permissions", get(board_api::grants).put(board_api::set_grants))
        .route("/api/boards/{id}/home", post(board_api::set_home))
        .route("/api/boards/{id}/preview", post(board_api::preview))
        .route("/api/items/{id}/action", post(board_api::item_action))
        // people
        .route("/api/users", post(manage_api::create_user))
        .route("/api/users/{id}", put(manage_api::update_user).delete(manage_api::delete_user))
        .route("/api/users/{id}/password", put(manage_api::set_user_password))
        .route("/api/groups", post(manage_api::create_group))
        .route("/api/groups/{id}", put(manage_api::update_group).delete(manage_api::delete_group))
        .route("/api/server-settings", put(manage_api::save_server_settings))
        .route("/api/media", post(api::upload).layer(DefaultBodyLimit::max(20 * 1024 * 1024)))
        .route("/api/geocode", get(api::geocode))
        .route_layer(middleware::from_fn(require_header));

    let mut router = Router::new()
        .route("/", get(pages::home))
        .route("/init", get(pages::init))
        .route("/login", get(pages::login).post(pages::do_login))
        .route("/logout", post(pages::logout))
        .route("/boards/{name}", get(pages::board))
        .route("/boards/{name}/settings", get(pages::board_settings))
        .route("/manage", get(pages::manage))
        .route("/manage/{*section}", get(pages::manage))
        .route("/profile", get(pages::profile))
        .route("/api/status", get(api::status))
        .route("/api/search", get(api::search))
        .route("/api/items/{id}/data", get(board_api::item_data))
        .route("/uploads/{name}", get(api::uploaded))
        .route("/healthz", get(|| async { "ok" }))
        .route("/assets/{*path}", get(assets::serve))
        .route("/favicon.svg", get(assets::favicon))
        .merge(changes);
    if *assets::DEV_RELOAD {
        router = router.route("/__dev/boot", get(assets::dev_boot));
    }
    router.fallback(pages::not_found).layer(CompressionLayer::new()).with_state(state)
}

/// Changes must carry `X-Hearth`. Reads don't need it: they change nothing, and a cross-site
/// page can't read the answer anyway.
async fn require_header(req: Request, next: Next) -> Response {
    let reads = matches!(*req.method(), axum::http::Method::GET | axum::http::Method::HEAD);
    if !reads && req.headers().get("x-hearth").is_none() {
        return ApiError::new(StatusCode::FORBIDDEN, "Missing X-Hearth header.").into_response();
    }
    next.run(req).await
}

// --- errors --------------------------------------------------------------------------------

pub struct ApiError(pub StatusCode, pub String);

impl ApiError {
    pub fn new(code: StatusCode, msg: impl Into<String>) -> Self {
        ApiError(code, msg.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::Database(d) = &e {
            if d.is_unique_violation() {
                return bad("That name is already taken.");
            }
        }
        eprintln!("hearth: database error: {e}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "Hearth couldn't read or write its database.".into())
    }
}

pub fn bad(msg: impl Into<String>) -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, msg.into())
}

pub fn forbidden() -> ApiError {
    ApiError(StatusCode::FORBIDDEN, "You don't have permission to do that.".into())
}

pub fn not_found(what: &str) -> ApiError {
    ApiError(StatusCode::NOT_FOUND, format!("That {what} doesn't exist (any more). Reload the page."))
}

pub type ApiResult<T> = Result<Json<T>, ApiError>;

/// Fail unless the viewer holds a global permission.
pub fn need(v: &Viewer, permission: &str) -> Result<(), ApiError> {
    if v.has(permission) { Ok(()) } else { Err(forbidden()) }
}

pub fn need_admin(v: &Viewer) -> Result<(), ApiError> {
    need(v, "admin")
}
