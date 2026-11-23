mod assets;
mod auth;
mod board;
mod config;
mod integrations;
mod pages;
mod scenes;
mod settings;
mod status;
mod web;
mod widgets;

use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("hearth: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = config::Config::from_env()?;

    std::fs::create_dir_all(&cfg.data_dir)
        .map_err(|e| format!("can't create data folder {}: {e}", cfg.data_dir.display()))?;
    let db_path = cfg.data_dir.join("hearth.db");
    let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5));
    let pool = SqlitePoolOptions::new().max_connections(4).connect_with(opts).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let settings = Arc::new(settings::Store::load(pool.clone()).await?);

    // Home servers often use self-signed certificates, so don't insist on valid ones for
    // status checks and integrations.
    let client = reqwest::Client::builder()
        .user_agent(concat!("Hearth/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(8))
        .connect_timeout(Duration::from_secs(4))
        .danger_accept_invalid_certs(true)
        .redirect(reqwest::redirect::Policy::limited(4))
        .build()?;

    let status = Arc::new(status::Status::default());
    status::spawn(pool.clone(), settings.clone(), status.clone(), client.clone());

    let state = Arc::new(web::AppState {
        pool,
        settings,
        status,
        client,
        integrations: integrations::Cache::default(),
        weather: widgets::WeatherCache::default(),
        machine: widgets::Machine::default(),
        cfg: cfg.clone(),
    });

    let listener = tokio::net::TcpListener::bind(&cfg.bind)
        .await
        .map_err(|e| format!("can't listen on {}: {e}", cfg.bind))?;
    eprintln!("hearth: serving on http://{}", cfg.bind);
    if cfg.password.is_none() {
        eprintln!("hearth: no HEARTH_PASSWORD set, so anyone who can reach this page can change the board");
    }
    axum::serve(listener, web::router(state))
        .with_graceful_shutdown(shutdown())
        .await?;
    Ok(())
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {}
        () = term => {}
    }
}
