//! qBittorrent: torrents, transfer rates, pause/resume/delete.
//! Ported from Homarr's download-client/qbittorrent/qbittorrent-integration.ts.
//!
//! Authenticates with an API key (qBittorrent 5.2+, as a bearer token) or with a username
//! and password through the WebUI login, which returns an `SID` cookie.

use reqwest::RequestBuilder;
use serde_json::Value;

use super::util::{expect_array, num, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("qBittorrent", |c| Box::pin(test(c)));
    r.version.insert("qBittorrent", |c| Box::pin(version(c)));
    r.downloads
        .insert("qBittorrent", |c, q| Box::pin(downloads(c, q)));
    r.download_action
        .insert("qBittorrent", |c, a| Box::pin(action(c, a)));
    r.stats.insert("qBittorrent", |c| Box::pin(stats(c)));
}

/// An authenticated request to the WebUI API (`/api/v2/...`).
struct Session {
    c: Ctx,
    cookie: Option<String>,
}

impl Session {
    async fn open(c: Ctx) -> R<Self> {
        if c.has_secret("apiKey") {
            return Ok(Session { c, cookie: None });
        }
        let res = c
            .post("/api/v2/auth/login")
            .header("Referer", c.url(""))
            .form(&[
                ("username", c.secret("username")?),
                ("password", c.secret("password")?),
            ])
            .send()
            .await?;
        if !res.status().is_success() {
            return Err(Error::from_status(res.status()));
        }
        let cookie = res
            .headers()
            .get_all("set-cookie")
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find_map(|c| {
                c.split(';')
                    .next()
                    .filter(|kv| kv.starts_with("SID="))
                    .map(str::to_string)
            })
            .ok_or(Error::Unauthorized)?;
        Ok(Session {
            c,
            cookie: Some(cookie),
        })
    }

    fn auth(&self, req: RequestBuilder) -> R<RequestBuilder> {
        Ok(match &self.cookie {
            Some(cookie) => req
                .header("Cookie", cookie)
                .header("Referer", self.c.url("")),
            None => req.bearer_auth(self.c.secret("apiKey")?),
        })
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> R<Value> {
        let req = self.auth(self.c.get(&format!("/api/v2{path}")).query(query))?;
        self.c.json(req).await
    }

    async fn get_text(&self, path: &str) -> R<String> {
        let req = self.auth(self.c.get(&format!("/api/v2{path}")))?;
        self.c.text(req).await
    }

    async fn post(&self, path: &str, form: &[(&str, &str)]) -> R<()> {
        let req = self.auth(self.c.post(&format!("/api/v2{path}")).form(form))?;
        self.c.ok(req).await
    }
}

async fn test(c: Ctx) -> R<()> {
    let s = Session::open(c).await?;
    s.get_text("/app/version").await.map(|_| ())
}

async fn version(c: Ctx) -> R<ServiceVersion> {
    let s = Session::open(c).await?;
    Ok(ServiceVersion {
        version: s
            .get_text("/app/version")
            .await?
            .trim()
            .trim_start_matches('v')
            .to_string(),
    })
}

/// qBittorrent's many states, folded into Homarr's four torrent states.
fn state(s: &str) -> &'static str {
    match s {
        "downloading" | "forcedDL" | "metaDL" | "forcedMetaDL" | "checkingDL" | "allocating"
        | "queuedDL" => "leeching",
        "uploading" | "forcedUP" | "checkingUP" | "queuedUP" => "seeding",
        "pausedDL" | "pausedUP" | "stoppedDL" | "stoppedUP" => "paused",
        "stalledDL" | "stalledUP" => "stalled",
        _ => "unknown",
    }
}

async fn downloads(c: Ctx, q: DownloadsQuery) -> R<DownloadClientJobsAndStatus> {
    let s = Session::open(c).await?;
    let limit = q.limit.to_string();
    let query = [
        ("limit", limit.as_str()),
        ("sort", "added_on"),
        ("reverse", "true"),
    ];
    // Rates and the paused state are client-wide, not just over the torrents listed.
    let (torrents, info, running) = tokio::try_join!(
        s.get("/torrents/info", &query),
        s.get("/transfer/info", &[]),
        s.get("/torrents/info", &[("filter", "running"), ("limit", "1")])
    )?;
    let now_ms = chrono::Utc::now().timestamp_millis() as f64;
    let items: Vec<DownloadClientItem> = expect_array(torrents, "torrents")?
        .iter()
        .map(|t| {
            let progress = num(&t["progress"]);
            let eta = num(&t["eta"]);
            DownloadClientItem {
                id: text(&t["hash"]),
                index: num(&t["priority"]) as usize,
                name: text(&t["name"]),
                kind: "torrent".into(),
                size: num(&t["size"]),
                sent: Some(num(&t["uploaded"])),
                received: Some(num(&t["downloaded"])),
                down_speed: (progress < 1.0).then(|| num(&t["dlspeed"])),
                up_speed: Some(num(&t["upspeed"])),
                time: if progress >= 1.0 {
                    (num(&t["completion_on"]) * 1000.0 - now_ms).min(-1.0)
                } else if eta >= 8_640_000.0 {
                    0.0
                } else {
                    (eta * 1000.0).max(0.0)
                },
                added: Some(num(&t["added_on"]) * 1000.0),
                state: state(t["state"].as_str().unwrap_or("")).into(),
                progress,
                category: t["category"]
                    .as_str()
                    .filter(|c| !c.is_empty())
                    .map(|c| vec![c.to_string()]),
            }
        })
        .collect();
    let paused = none_running(&running);
    Ok(DownloadClientJobsAndStatus {
        status: DownloadClientStatus {
            paused,
            rates: Rates {
                down: num(&info["dl_info_speed"]),
                up: Some(num(&info["up_info_speed"])),
            },
            types: vec!["torrent".into()],
        },
        items,
    })
}

/// The client counts as paused when `/torrents/info?filter=running` lists nothing.
fn none_running(running: &Value) -> bool {
    running.as_array().is_some_and(|a| a.is_empty())
}

async fn action(c: Ctx, a: DownloadAction) -> R<()> {
    let s = Session::open(c).await?;
    // qBittorrent 5 renamed pause/resume to stop/start; try the new name first.
    let both = |new: &'static str, old: &'static str| (new, old);
    let (paths, hashes, extra): ((&str, &str), String, Option<(&str, String)>) = match a {
        DownloadAction::PauseQueue => (
            both("/torrents/stop", "/torrents/pause"),
            "all".into(),
            None,
        ),
        DownloadAction::ResumeQueue => (
            both("/torrents/start", "/torrents/resume"),
            "all".into(),
            None,
        ),
        DownloadAction::PauseItem { id } => (both("/torrents/stop", "/torrents/pause"), id, None),
        DownloadAction::ResumeItem { id } => {
            (both("/torrents/start", "/torrents/resume"), id, None)
        }
        DownloadAction::DeleteItem { id, from_disk } => (
            both("/torrents/delete", "/torrents/delete"),
            id,
            Some(("deleteFiles", from_disk.to_string())),
        ),
    };
    let mut form: Vec<(&str, &str)> = vec![("hashes", hashes.as_str())];
    if let Some((k, v)) = &extra {
        form.push((k, v.as_str()));
    }
    match s.post(paths.0, &form).await {
        Err(Error::NotFound) if paths.0 != paths.1 => s.post(paths.1, &form).await,
        other => other,
    }
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let data = downloads(
        c,
        DownloadsQuery {
            limit: 1000,
            ..Default::default()
        },
    )
    .await?;
    let leeching = data.items.iter().filter(|i| i.state == "leeching").count();
    let seeding = data.items.iter().filter(|i| i.state == "seeding").count();
    Ok(vec![
        stat(
            "Down",
            format!("{}/s", super::util::bytes(data.status.rates.down)),
        ),
        stat(
            "Up",
            format!(
                "{}/s",
                super::util::bytes(data.status.rates.up.unwrap_or(0.0))
            ),
        ),
        stat("Leeching", thousands(leeching as f64)),
        stat("Seeding", thousands(seeding as f64)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paused_only_when_nothing_runs_client_wide() {
        assert!(none_running(&json!([])));
        assert!(!none_running(
            &json!([{ "hash": "a", "state": "uploading" }])
        ));
        // An answer that isn't a list says nothing about the client, so it isn't paused.
        assert!(!none_running(&json!({ "error": "x" })));
    }

    #[test]
    fn folds_states() {
        assert_eq!(state("forcedDL"), "leeching");
        assert_eq!(state("stoppedUP"), "paused");
        assert_eq!(state("stalledUP"), "stalled");
        assert_eq!(state("moving"), "unknown");
    }
}
