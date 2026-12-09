//! aria2: torrents and plain downloads over JSON-RPC, pause/resume/delete.
//! Ported from Homarr's download-client/aria2/aria2-integration.ts. The optional API key is
//! aria2's RPC secret, sent as a `token:<secret>` first parameter.

use serde_json::{Value, json};

use super::util::{num, opt_text, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert("aria2", AdapterAuth::Dynamic(http_auth));
    r.test.insert("aria2", |c| Box::pin(test(c)));
    r.downloads
        .insert("aria2", |c, q| Box::pin(downloads(c, q)));
    r.download_action
        .insert("aria2", |c, a| Box::pin(action(c, a)));
    r.stats.insert("aria2", |c| Box::pin(stats(c)));
}

const KEYS: &[&str] = &[
    "bittorrent",
    "uploadLength",
    "uploadSpeed",
    "downloadSpeed",
    "totalLength",
    "completedLength",
    "files",
    "status",
    "gid",
];

async fn call(c: &Ctx, method: &str, params: Vec<Value>) -> R<Value> {
    let mut all = Vec::with_capacity(params.len() + 1);
    if c.has_secret("apiKey") {
        all.push(json!(format!("token:{}", c.secret("apiKey")?)));
    }
    all.extend(params);
    let id = format!(
        "hearth-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    );
    let body =
        json!({ "jsonrpc": "2.0", "id": id, "method": format!("aria2.{method}"), "params": all });
    // aria2 answers errors (a wrong secret, say) with 400 and a JSON-RPC error body.
    let res = c.post("/jsonrpc").json(&body).send().await?;
    let status = res.status();
    let mut v: Value = res.json().await.map_err(|_| Error::from_status(status))?;
    if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
        let msg = text(&e["message"]);
        return Err(if msg == "Unauthorized" {
            Error::Unauthorized
        } else {
            Error::Other(format!("aria2 refused the request: {msg}"))
        });
    }
    if !status.is_success() {
        return Err(Error::from_status(status));
    }
    Ok(v["result"].take())
}

async fn test(c: Ctx) -> R<()> {
    call(&c, "getVersion", vec![]).await.map(|_| ())
}

fn state(status: &str, torrent: bool, progress: f64) -> &'static str {
    match status {
        "active" if torrent => {
            // aria2 reports a finished torrent that's only seeding as "active" too.
            if progress >= 1.0 {
                "seeding"
            } else {
                "leeching"
            }
        }
        "active" => "downloading",
        "waiting" => "queued",
        "paused" => "paused",
        "complete" => "completed",
        "error" => "failed",
        _ => "unknown",
    }
}

fn eta(completed: f64, total: f64, speed: f64) -> f64 {
    if speed == 0.0 || completed >= total {
        0.0
    } else {
        ((total - completed) / speed).floor() * 1000.0
    }
}

/// A torrent's name may be a string or `{ "utf-8": "…" }`.
fn torrent_name(v: &Value) -> Option<String> {
    opt_text(v).or_else(|| opt_text(&v["utf-8"]))
}

fn basename(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .to_string()
}

fn map(
    active: &Value,
    waiting: &Value,
    stopped: &Value,
    global: &Value,
    limit: usize,
) -> DownloadClientJobsAndStatus {
    let downloads: Vec<&Value> = [active, waiting, stopped]
        .into_iter()
        .flat_map(|v| v.as_array().into_iter().flatten())
        .take(limit)
        .collect();
    let paused = downloads.iter().all(|d| d["status"] == "paused");
    let items = downloads
        .iter()
        .enumerate()
        .map(|(index, d)| {
            let (total, completed) = (num(&d["totalLength"]), num(&d["completedLength"]));
            let progress = if total > 0.0 { completed / total } else { 0.0 };
            let torrent = d["bittorrent"].is_object();
            let name =
                torrent_name(&d["bittorrent"]["info"]["name"]).unwrap_or_else(
                    || match d["files"][0]["path"].as_str() {
                        Some(p) => basename(p),
                        None => "Unknown".into(),
                    },
                );
            DownloadClientItem {
                id: text(&d["gid"]),
                index,
                name,
                kind: if torrent { "torrent" } else { "miscellaneous" }.into(),
                size: total,
                sent: Some(num(&d["uploadLength"])),
                down_speed: Some(num(&d["downloadSpeed"])),
                up_speed: Some(num(&d["uploadSpeed"])),
                time: eta(completed, total, num(&d["downloadSpeed"])),
                state: state(d["status"].as_str().unwrap_or(""), torrent, progress).into(),
                progress,
                category: Some(vec![]),
                ..Default::default()
            }
        })
        .collect();
    DownloadClientJobsAndStatus {
        status: DownloadClientStatus {
            paused,
            rates: Rates {
                down: num(&global["downloadSpeed"]),
                up: Some(num(&global["uploadSpeed"])),
            },
            types: vec!["torrent".into(), "miscellaneous".into()],
        },
        items,
    }
}

async fn downloads(c: Ctx, q: DownloadsQuery) -> R<DownloadClientJobsAndStatus> {
    let page = || vec![json!(0), json!(q.limit), json!(KEYS)];
    let (active, waiting, stopped, global) = tokio::try_join!(
        call(&c, "tellActive", vec![]),
        call(&c, "tellWaiting", page()),
        call(&c, "tellStopped", page()),
        call(&c, "getGlobalStat", vec![]),
    )?;
    Ok(map(&active, &waiting, &stopped, &global, q.limit))
}

async fn action(c: Ctx, a: DownloadAction) -> R<()> {
    match a {
        DownloadAction::PauseQueue => call(&c, "pauseAll", vec![]).await?,
        DownloadAction::ResumeQueue => call(&c, "unpauseAll", vec![]).await?,
        DownloadAction::PauseItem { id } => call(&c, "pause", vec![json!(id)]).await?,
        DownloadAction::ResumeItem { id } => call(&c, "unpause", vec![json!(id)]).await?,
        DownloadAction::DeleteItem { id, from_disk } => {
            // Downloads still in progress are removed; finished ones only have a result to drop.
            // aria2 can't delete files, so like Homarr this picks remove vs forceRemove.
            let st = call(&c, "tellStatus", vec![json!(id), json!(["status"])]).await?;
            match st["status"].as_str().unwrap_or("") {
                "active" | "waiting" | "paused" => {
                    call(
                        &c,
                        if from_disk { "remove" } else { "forceRemove" },
                        vec![json!(id)],
                    )
                    .await?
                }
                _ => call(&c, "removeDownloadResult", vec![json!(id)]).await?,
            }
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
        // aria2 takes its secret inside each JSON-RPC call, which the request's author writes.
        if c.has_secret("apiKey") {
            return Err(Error::Other(
                "aria2 sends its secret inside each JSON-RPC call, so the Custom API widget can only call it without one.".into(),
            ));
        }
        Ok(req)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_downloads() {
        let active = json!([
            { "gid": "1", "status": "active", "totalLength": "1000", "completedLength": "1000", "uploadLength": "50",
              "downloadSpeed": "0", "uploadSpeed": "10", "files": [], "bittorrent": { "info": { "name": "Seeded" } } },
            { "gid": "2", "status": "active", "totalLength": "1000", "completedLength": "250", "uploadLength": "0",
              "downloadSpeed": "75", "uploadSpeed": "0", "files": [{ "path": "/downloads/file.iso" }] }
        ]);
        let waiting = json!([
            { "gid": "3", "status": "paused", "totalLength": "0", "completedLength": "0", "uploadLength": "0",
              "downloadSpeed": "0", "uploadSpeed": "0", "files": [], "bittorrent": { "info": { "name": { "utf-8": "Utf" } } } }
        ]);
        let stopped = json!([{ "gid": "4", "status": "error", "totalLength": "1", "completedLength": "0", "files": [] }]);
        let global = json!({ "downloadSpeed": "75", "uploadSpeed": "10" });
        let d = map(&active, &waiting, &stopped, &global, 10);
        assert_eq!(d.items.len(), 4);
        assert!(!d.status.paused);
        assert_eq!(d.status.rates.up, Some(10.0));
        let names: Vec<_> = d.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["Seeded", "file.iso", "Utf", "Unknown"]);
        let states: Vec<_> = d.items.iter().map(|i| i.state.as_str()).collect();
        assert_eq!(states, ["seeding", "downloading", "paused", "failed"]);
        assert_eq!(d.items[1].kind, "miscellaneous");
        assert_eq!(d.items[1].time, 10_000.0);
        assert_eq!(d.items[1].progress, 0.25);
        assert_eq!(map(&active, &waiting, &stopped, &global, 2).items.len(), 2);
    }
}
