//! Deluge: torrents through the Web UI's JSON-RPC, pause/resume/delete.
//! Ported from Homarr's download-client/deluge/deluge-integration.ts, which uses the
//! `@ctrl/deluge` client: log in with `auth.login` (a `_session_id` cookie), make sure the
//! Web UI is connected to a daemon, then call `web.update_ui` and `core.*`.

use serde_json::{Value, json};

use super::util::{num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("deluge", AdapterAuth::Dynamic(http_auth));
    r.test.insert("deluge", |c| Box::pin(test(c)));
    r.downloads
        .insert("deluge", |c, q| Box::pin(downloads(c, q)));
    r.download_action
        .insert("deluge", |c, a| Box::pin(action(c, a)));
    r.stats.insert("deluge", |c| Box::pin(stats(c)));
}

/// The torrent fields the widget needs.
const FIELDS: &[&str] = &[
    "name",
    "state",
    "progress",
    "queue",
    "total_wanted",
    "total_uploaded",
    "download_payload_rate",
    "upload_payload_rate",
    "eta",
    "time_added",
    "completed_time",
    "label",
];

struct Session {
    c: Ctx,
    cookie: String,
}

/// The `result` of a JSON-RPC answer, or its error.
fn result(mut v: Value) -> R<Value> {
    if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
        // Error code 1 is "Not authenticated".
        if e["code"] == 1 {
            return Err(Error::Unauthorized);
        }
        return Err(Error::Other(format!(
            "Deluge refused the request: {}",
            text(&e["message"])
        )));
    }
    Ok(v["result"].take())
}

impl Session {
    async fn login(c: Ctx) -> R<Self> {
        let res = c
            .post("/json")
            .json(&json!({ "method": "auth.login", "params": [c.secret("password")?], "id": 1 }))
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
            .filter_map(|v| v.split(';').next())
            .filter(|kv| !kv.is_empty())
            .collect::<Vec<_>>()
            .join("; ");
        let ok = result(res.json().await?)?;
        if ok != true || cookie.is_empty() {
            return Err(Error::Unauthorized);
        }
        Ok(Session { c, cookie })
    }

    async fn call(&self, method: &str, params: Value) -> R<Value> {
        let req = self
            .c
            .post("/json")
            .header("Cookie", &self.cookie)
            .json(&json!({ "method": method, "params": params, "id": 2 }));
        result(self.c.json(req).await?)
    }

    /// Log in, and connect the Web UI to its first daemon if it isn't connected yet.
    async fn open(c: Ctx) -> R<Self> {
        let s = Self::login(c).await?;
        if s.call("web.connected", json!([])).await? != true {
            let hosts = s.call("web.get_hosts", json!([])).await?;
            let host = hosts
                .get(0)
                .and_then(|h| h.get(0))
                .and_then(Value::as_str)
                .map(str::to_string);
            let Some(host) = host else {
                return Err(Error::Other("Deluge's Web UI isn't connected to a daemon. Add one in its connection manager.".into()));
            };
            s.call("web.connect", json!([host])).await?;
        }
        Ok(s)
    }

    async fn torrent_ids(&self) -> R<Vec<String>> {
        let ui = self.call("web.update_ui", json!([["name"], {}])).await?;
        Ok(ui["torrents"]
            .as_object()
            .map(|t| t.keys().cloned().collect())
            .unwrap_or_default())
    }
}

async fn test(c: Ctx) -> R<()> {
    Session::login(c).await.map(|_| ())
}

fn state(s: &str) -> &'static str {
    match s {
        "Queued" | "Checking" | "Allocating" | "Downloading" => "leeching",
        "Seeding" => "seeding",
        "Paused" => "paused",
        _ => "unknown",
    }
}

fn map(ui: &Value, limit: usize, now_secs: f64) -> DownloadClientJobsAndStatus {
    let empty = serde_json::Map::new();
    let torrents = ui["torrents"].as_object().unwrap_or(&empty);
    let paused = torrents
        .values()
        .all(|t| state(t["state"].as_str().unwrap_or("")) == "paused");
    let status = DownloadClientStatus {
        paused,
        rates: Rates {
            down: num(&ui["stats"]["download_rate"]).floor(),
            up: Some(num(&ui["stats"]["upload_rate"]).floor()),
        },
        types: vec!["torrent".into()],
    };
    let items = torrents
        .iter()
        .take(limit)
        .map(|(id, t)| {
            let done = num(&t["progress"]) >= 100.0;
            DownloadClientItem {
                id: id.clone(),
                index: num(&t["queue"]).max(0.0) as usize,
                name: text(&t["name"]),
                kind: "torrent".into(),
                size: num(&t["total_wanted"]),
                sent: Some(num(&t["total_uploaded"])),
                down_speed: (!done).then(|| num(&t["download_payload_rate"])),
                up_speed: Some(num(&t["upload_payload_rate"])),
                time: if done {
                    ((num(&t["completed_time"]) - now_secs) * 1000.0).min(-1.0)
                } else {
                    (num(&t["eta"]) * 1000.0).max(0.0)
                },
                added: Some(num(&t["time_added"]) * 1000.0),
                state: state(t["state"].as_str().unwrap_or("")).into(),
                progress: num(&t["progress"]) / 100.0,
                category: t["label"]
                    .as_str()
                    .filter(|l| !l.is_empty())
                    .map(|l| vec![l.to_string()]),
                ..Default::default()
            }
        })
        .collect();
    DownloadClientJobsAndStatus { status, items }
}

async fn downloads(c: Ctx, q: DownloadsQuery) -> R<DownloadClientJobsAndStatus> {
    let s = Session::open(c).await?;
    // Deluge can't limit how many torrents it returns.
    let ui = s.call("web.update_ui", json!([FIELDS, {}])).await?;
    Ok(map(&ui, q.limit, chrono::Utc::now().timestamp() as f64))
}

async fn action(c: Ctx, a: DownloadAction) -> R<()> {
    let s = Session::open(c).await?;
    match a {
        DownloadAction::PauseQueue => {
            s.call("core.pause_torrent", json!([s.torrent_ids().await?]))
                .await?
        }
        DownloadAction::ResumeQueue => {
            s.call("core.resume_torrent", json!([s.torrent_ids().await?]))
                .await?
        }
        DownloadAction::PauseItem { id } => s.call("core.pause_torrent", json!([[id]])).await?,
        DownloadAction::ResumeItem { id } => s.call("core.resume_torrent", json!([[id]])).await?,
        DownloadAction::DeleteItem { id, from_disk } => {
            s.call("core.remove_torrent", json!([id, from_disk]))
                .await?
        }
    };
    Ok(())
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let data = downloads(
        c,
        DownloadsQuery {
            limit: 1,
            ..Default::default()
        },
    )
    .await?;
    Ok(super::sabnzbd::download_stats(&data.status))
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        let s = Session::login(c).await?;
        Ok(req.header("Cookie", s.cookie))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_update_ui() {
        let ui = json!({
            "stats": { "download_rate": 1500.7, "upload_rate": 300.2 },
            "torrents": {
                "abc": { "name": "Linux ISO", "state": "Downloading", "progress": 50.0, "queue": 0,
                         "total_wanted": 2000, "total_uploaded": 100, "download_payload_rate": 1000,
                         "upload_payload_rate": 50, "eta": 30, "time_added": 1_000, "completed_time": 0, "label": "iso" },
                "def": { "name": "Done", "state": "Seeding", "progress": 100.0, "queue": -1,
                         "total_wanted": 10, "total_uploaded": 20, "download_payload_rate": 0,
                         "upload_payload_rate": 5, "eta": 0, "time_added": 500, "completed_time": 1_900, "label": "" }
            }
        });
        let d = map(&ui, 10, 2_000.0);
        assert!(!d.status.paused);
        assert_eq!(d.status.rates.down, 1500.0);
        assert_eq!(d.status.rates.up, Some(300.0));
        let a = d.items.iter().find(|i| i.id == "abc").unwrap();
        assert_eq!(
            (a.state.as_str(), a.progress, a.time),
            ("leeching", 0.5, 30_000.0)
        );
        assert_eq!(a.down_speed, Some(1000.0));
        assert_eq!(a.category, Some(vec!["iso".to_string()]));
        let b = d.items.iter().find(|i| i.id == "def").unwrap();
        assert_eq!(
            (b.state.as_str(), b.time, b.down_speed, b.index),
            ("seeding", -100_000.0, None, 0)
        );
        assert_eq!(b.category, None);
        assert_eq!(map(&ui, 1, 0.0).items.len(), 1);
    }

    #[test]
    fn rpc_errors() {
        assert!(matches!(
            result(
                json!({ "result": null, "error": { "code": 1, "message": "Not authenticated" } })
            ),
            Err(Error::Unauthorized)
        ));
        assert_eq!(
            result(json!({ "result": true, "error": null })).unwrap(),
            json!(true)
        );
    }

    #[test]
    fn all_paused() {
        let ui = json!({ "stats": {}, "torrents": { "a": { "state": "Paused" } } });
        assert!(map(&ui, 10, 0.0).status.paused);
    }
}
