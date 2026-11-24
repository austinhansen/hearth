mod assets;
mod auth;
mod boards;
mod catalog;
mod cli;
mod config;
mod crypto;
mod db;
mod fonts;
mod healthcheck;
mod integrations;
mod people;
mod permissions;
mod scenes;
mod status;
mod system;
mod tokens;
mod web;
mod widgets;

use std::sync::Arc;
use std::time::Duration;

fn main() {
    // Docker runs this every 30 seconds, so it runs before the async runtime starts and stays
    // small; see src/healthcheck.rs.
    if std::env::args().nth(1).as_deref() == Some("healthcheck") {
        if let Err(e) = healthcheck::run() {
            eprintln!("hearth healthcheck: {e}");
            std::process::exit(1);
        }
        return;
    }
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("can't start the async runtime")
        .block_on(start());
}

async fn start() {
    // Any command other than `serve` is the command line; see src/cli.
    if let cli::Run::Done(code) = cli::main().await {
        std::process::exit(code);
    }
    if let Err(e) = run().await {
        eprintln!("hearth: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = config::Config::from_env()?;
    std::fs::create_dir_all(&cfg.data_dir)
        .map_err(|e| format!("can't create data folder {}: {e}", cfg.data_dir.display()))?;
    let pool = db::open(&cfg.data_dir).await?;
    let secrets = crypto::SecretBox::load(&cfg.data_dir, cfg.secret_key.as_deref())?;
    people::ensure_builtin_groups(&pool).await?;
    catalog::seed_search_engines(&pool).await?;

    // Home servers often use self-signed certificates, so don't insist on valid ones for
    // status checks and integrations.
    let client = reqwest::Client::builder()
        .user_agent(concat!("Hearth/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(10))
        .connect_timeout(Duration::from_secs(5))
        .danger_accept_invalid_certs(true)
        .redirect(reqwest::redirect::Policy::limited(4))
        .build()?;

    let status = Arc::new(status::Status::default());
    let interval: u64 = db::get_setting(&pool, "statusInterval")
        .await?
        .unwrap_or(30);
    status::spawn(
        pool.clone(),
        Duration::from_secs(interval.clamp(10, 3600)),
        status.clone(),
        client.clone(),
    );

    // Touch the registries so a broken definition fails at startup, not on first use.
    let _ = (&*integrations::REGISTRY, &*widgets::REGISTRY);

    let state = Arc::new(web::AppState {
        pool: pool.clone(),
        cfg: cfg.clone(),
        secrets,
        status,
        client,
        machine: system::Machine::default(),
    });

    let listener = tokio::net::TcpListener::bind(&cfg.bind)
        .await
        .map_err(|e| format!("can't listen on {}: {e}", cfg.bind))?;
    eprintln!("hearth: serving on http://{}", cfg.bind);
    if people::user_count(&pool).await? == 0 {
        eprintln!("hearth: no users yet; open the page to create the first administrator");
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
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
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
