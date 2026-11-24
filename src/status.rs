//! Checks in the background whether each app in the catalogue answers, for the coloured
//! light on app items.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use sqlx::SqlitePool;
use tokio::sync::Notify;
use tokio::task::JoinSet;

use crate::catalog;

#[derive(Clone, Serialize)]
pub struct Ping {
    pub up: bool,
    /// Round trip in milliseconds.
    pub ms: u64,
    /// HTTP status, or none when there was no answer.
    pub code: Option<u16>,
    /// What went wrong, in a few words.
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Status {
    results: RwLock<HashMap<String, Ping>>,
    /// Wakes the checker early, e.g. right after an app is added.
    pub wake: Notify,
}

impl Status {
    pub fn snapshot(&self) -> HashMap<String, Ping> {
        self.results.read().unwrap().clone()
    }
}

pub async fn check(client: &reqwest::Client, url: &str) -> Ping {
    let start = Instant::now();
    // HEAD first, as it's cheapest; some apps refuse it, so fall back to GET.
    let mut res = client.head(url).send().await;
    if matches!(&res, Ok(r) if r.status() == reqwest::StatusCode::METHOD_NOT_ALLOWED || r.status() == reqwest::StatusCode::NOT_IMPLEMENTED)
    {
        res = client.get(url).send().await;
    }
    let ms = start.elapsed().as_millis() as u64;
    match res {
        // A login wall (401/403) or redirect still means the app is running.
        Ok(r) => Ping {
            up: r.status().as_u16() < 500,
            ms,
            code: Some(r.status().as_u16()),
            error: None,
        },
        Err(e) => Ping {
            up: false,
            ms,
            code: None,
            error: Some(
                if e.is_timeout() {
                    "timed out"
                } else if e.is_connect() {
                    "can't connect"
                } else {
                    "no answer"
                }
                .into(),
            ),
        },
    }
}

/// Check every app in the catalogue every `every`, or sooner when woken.
pub fn spawn(pool: SqlitePool, every: Duration, status: Arc<Status>, client: reqwest::Client) {
    tokio::spawn(async move {
        loop {
            match catalog::apps(&pool).await {
                Ok(apps) => {
                    let mut set = JoinSet::new();
                    for app in apps {
                        if let Some(url) = app.check_url() {
                            let (client, url) = (client.clone(), url.to_string());
                            set.spawn(async move { (app.id, check(&client, &url).await) });
                        }
                    }
                    let mut fresh = HashMap::new();
                    while let Some(Ok((id, ping))) = set.join_next().await {
                        fresh.insert(id, ping);
                    }
                    *status.results.write().unwrap() = fresh;
                }
                Err(e) => eprintln!("hearth: status check couldn't read the apps: {e}"),
            }
            tokio::select! {
                () = tokio::time::sleep(every) => {}
                () = status.wake.notified() => {}
            }
        }
    });
}
