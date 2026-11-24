//! HTTP: shared state, routes, guards and errors.

pub mod api;
pub mod board_api;
pub mod edit_api;
pub mod manage_api;
pub mod mcp;
pub mod openapi;
pub mod pages;
pub mod read_api;

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, FromRequest, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use serde_json::json;
use sqlx::SqlitePool;
use tower_http::compression::CompressionLayer;

use crate::auth::{self, Viewer};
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
        .route(
            "/api/profile/password",
            put(manage_api::change_own_password),
        )
        // catalogue
        .route(
            "/api/apps",
            get(edit_api::list_apps).post(manage_api::create_app),
        )
        .route(
            "/api/apps/{id}",
            put(manage_api::update_app)
                .patch(edit_api::update_app)
                .delete(manage_api::delete_app),
        )
        .route(
            "/api/integrations",
            get(edit_api::list_integrations).post(manage_api::create_integration),
        )
        .route("/api/integrations/test", post(manage_api::test_integration))
        .route(
            "/api/integrations/{id}",
            get(manage_api::get_integration)
                .put(manage_api::update_integration)
                .patch(edit_api::update_integration)
                .delete(manage_api::delete_integration),
        )
        .route(
            "/api/integrations/{id}/test",
            post(edit_api::test_saved_integration),
        )
        .route("/api/integration-kinds", get(edit_api::integration_kinds))
        .route(
            "/api/integration-kinds/{kind}",
            get(edit_api::integration_kind),
        )
        .route(
            "/api/integrations/{id}/permissions",
            get(manage_api::integration_grants).put(manage_api::set_integration_grants),
        )
        .route(
            "/api/search-engines",
            post(manage_api::create_search_engine),
        )
        .route(
            "/api/search-engines/{id}",
            put(manage_api::update_search_engine).delete(manage_api::delete_search_engine),
        )
        // boards
        .route("/api/boards", get(read_api::boards).post(board_api::create))
        .route(
            "/api/boards/{id}",
            get(read_api::board)
                .patch(edit_api::update_board)
                .delete(board_api::delete),
        )
        .route(
            "/api/boards/{id}/sections",
            get(edit_api::list_sections).post(edit_api::add_section),
        )
        .route(
            "/api/boards/{id}/sections/{section}",
            patch(edit_api::update_section).delete(edit_api::remove_section),
        )
        .route(
            "/api/boards/{id}/items",
            get(edit_api::list_items).post(edit_api::add_item),
        )
        .route(
            "/api/boards/{id}/items/{item}",
            get(edit_api::get_item)
                .patch(edit_api::update_item)
                .delete(edit_api::remove_item),
        )
        .route("/api/boards/{id}/duplicate", post(board_api::duplicate))
        .route("/api/boards/{id}/name", put(board_api::rename))
        .route(
            "/api/boards/{id}/visibility",
            put(board_api::set_visibility),
        )
        .route(
            "/api/boards/{id}/appearance",
            put(board_api::save_appearance),
        )
        .route("/api/boards/{id}/content", put(board_api::save_content))
        .route(
            "/api/boards/{id}/permissions",
            get(board_api::grants).put(board_api::set_grants),
        )
        .route("/api/boards/{id}/home", post(board_api::set_home))
        .route("/api/boards/{id}/preview", post(board_api::preview))
        .route("/api/items/{id}/action", post(board_api::item_action))
        // people
        .route("/api/users", post(manage_api::create_user))
        .route(
            "/api/users/{id}",
            put(manage_api::update_user).delete(manage_api::delete_user),
        )
        .route(
            "/api/users/{id}/password",
            put(manage_api::set_user_password),
        )
        .route("/api/groups", post(manage_api::create_group))
        .route(
            "/api/groups/{id}",
            put(manage_api::update_group).delete(manage_api::delete_group),
        )
        .route(
            "/api/server-settings",
            put(manage_api::save_server_settings),
        )
        // scripts and the command line
        .route("/api/me", get(read_api::me))
        .route("/api/manage", get(read_api::manage))
        .route("/api/widgets", get(edit_api::widgets))
        .route("/api/widgets/{kind}", get(edit_api::widget_detail))
        .route(
            "/api/tokens",
            get(read_api::list_tokens).post(read_api::create_token),
        )
        .route("/api/tokens/{id}", delete(read_api::revoke_token))
        .route(
            "/api/media",
            post(api::upload).layer(DefaultBodyLimit::max(20 * 1024 * 1024)),
        )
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
        .route(
            "/mcp",
            post(mcp::handle).get(mcp::no_stream).delete(mcp::no_stream),
        )
        .route("/api", get(openapi::index))
        .route("/api/openapi.json", get(openapi::spec))
        .route("/api/status", get(api::status))
        .route("/api/scenes/pick", get(api::scene_pick))
        .route("/api/search", get(api::search))
        .route("/api/items/{id}/data", get(board_api::item_data))
        .route(
            "/api/boards/{id}/header-weather",
            get(board_api::header_weather),
        )
        .route("/uploads/{name}", get(api::uploaded))
        .route("/healthz", get(healthz))
        .route("/assets/{*path}", get(assets::serve))
        .route("/favicon.svg", get(assets::favicon))
        .merge(changes);
    if *assets::DEV_RELOAD {
        router = router.route("/__dev/boot", get(assets::dev_boot));
    }
    router
        .fallback(pages::not_found)
        .layer(middleware::from_fn_with_state(state.clone(), check_bearer))
        .layer(CompressionLayer::new())
        .with_state(state)
}

/// For Docker's health check (`hearth healthcheck`) and monitors: the server answers and its
/// database does too.
async fn healthz(State(st): Shared) -> Response {
    match sqlx::query("SELECT 1").execute(&st.pool).await {
        Ok(_) => "ok".into_response(),
        Err(e) => (StatusCode::SERVICE_UNAVAILABLE, format!("database: {e}")).into_response(),
    }
}

/// A request with `Authorization: Bearer` must carry a valid API token: a wrong or revoked one
/// gets a clear 401 rather than being treated as an anonymous visitor.
async fn check_bearer(State(st): Shared, mut req: Request, next: Next) -> Response {
    if auth::bearer_token(req.headers()).is_some() {
        let viewer = match auth::load_viewer(&st.pool, req.headers()).await {
            Ok(v) => v,
            Err(e) => return ApiError::from(e).into_response(),
        };
        if !viewer.signed_in() {
            return ApiError::new(
                StatusCode::UNAUTHORIZED,
                "That API token isn't valid. It may have been revoked.",
            )
            .into_response();
        }
        req.extensions_mut().insert(viewer);
    }
    next.run(req).await
}

/// Changes made with the browser's session must carry `X-Hearth`, which a cross-site form can't
/// send. Reads don't need it: they change nothing, and a cross-site page can't read the answer.
/// Nor do requests with an API token: a browser never adds one by itself.
async fn require_header(req: Request, next: Next) -> Response {
    let reads = matches!(
        *req.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    );
    let token = auth::bearer_token(req.headers()).is_some();
    if !reads && !token && req.headers().get("x-hearth").is_none() {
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
        ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Hearth couldn't read or write its database.".into(),
        )
    }
}

pub fn bad(msg: impl Into<String>) -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, msg.into())
}

pub fn forbidden() -> ApiError {
    ApiError(
        StatusCode::FORBIDDEN,
        "You don't have permission to do that.".into(),
    )
}

pub fn not_found(what: &str) -> ApiError {
    ApiError(
        StatusCode::NOT_FOUND,
        format!("That {what} doesn't exist (any more). Reload the page."),
    )
}

pub type ApiResult<T> = Result<Json<T>, ApiError>;

/// A JSON request body whose mistakes (bad JSON, a wrong type, an unknown field) come back
/// as `{"error": ...}` like every other error, rather than as plain text.
pub struct Body<T>(pub T);

impl<S: Send + Sync, T: serde::de::DeserializeOwned> FromRequest<S> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(v)) => Ok(Body(v)),
            Err(r) => {
                let text = r.body_text();
                let text = text
                    .strip_prefix("Failed to deserialize the JSON body into the target type: ")
                    .unwrap_or(&text);
                Err(ApiError(
                    r.status(),
                    format!("That request body isn't right: {text}"),
                ))
            }
        }
    }
}

/// Fail unless the viewer holds a global permission.
pub fn need(v: &Viewer, permission: &str) -> Result<(), ApiError> {
    if v.has(permission) {
        Ok(())
    } else {
        Err(forbidden())
    }
}

pub fn need_admin(v: &Viewer) -> Result<(), ApiError> {
    need(v, "admin")
}

/// A Hearth with a fresh database in a temporary folder, for tests. Remove the folder after.
#[cfg(test)]
pub async fn test_state() -> (Arc<AppState>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("hearth-test-{}", crate::db::new_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pool = crate::db::open(&dir).await.unwrap();
    crate::people::ensure_builtin_groups(&pool).await.unwrap();
    let state = Arc::new(AppState {
        pool,
        secrets: SecretBox::load(&dir, None).unwrap(),
        cfg: Config {
            bind: String::new(),
            data_dir: dir.clone(),
            secret_key: None,
        },
        status: Default::default(),
        client: reqwest::Client::new(),
        machine: Default::default(),
    });
    (state, dir)
}
