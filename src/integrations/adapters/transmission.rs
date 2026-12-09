//! Transmission: torrents over its RPC, pause/resume/delete.
//! Ported from Homarr's download-client/transmission/transmission-integration.ts, which
//! uses the `@ctrl/transmission` client: POST `/transmission/rpc` with basic auth, and
//! repeat once with the `X-Transmission-Session-Id` a 409 answer hands out.

use reqwest::StatusCode;
use serde_json::{Value, json};

use super::util::{num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("transmission", |c| Box::pin(test(c)));
    r.downloads
        .insert("transmission", |c, q| Box::pin(downloads(c, q)));
    r.download_action
        .insert("transmission", |c, a| Box::pin(action(c, a)));
    r.stats.insert("transmission", |c| Box::pin(stats(c)));
}

const FIELDS: &[&str] = &[
    "hashString",
    "name",
    "status",
    "percentDone",
    "totalSize",
    "uploadedEver",
    "downloadedEver",
    "rateDownload",
    "rateUpload",
    "eta",
    "addedDate",
    "doneDate",
    "queuePosition",
    "labels",
];

/// Call an RPC method and return its `arguments`.
async fn call(c: &Ctx, method: &str, arguments: Value) -> R<Value> {
    let body = json!({ "method": method, "arguments": arguments });
    let mut session: Option<String> = None;
    for _ in 0..2 {
        let mut req = c.post("/transmission/rpc").json(&body);
        if c.has_secret("username") || c.has_secret("password") {
            req = req.basic_auth(
                c.secret("username").unwrap_or(""),
                Some(c.secret("password").unwrap_or("")),
            );
        }
        if let Some(id) = &session {
            req = req.header("X-Transmission-Session-Id", id);
        }
        let res = req.send().await?;
        if res.status() == StatusCode::CONFLICT {
            session = res
                .headers()
                .get("X-Transmission-Session-Id")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            if session.is_none() {
                return Err(Error::Status(409));
            }
            continue;
        }
        if !res.status().is_success() {
            return Err(Error::from_status(res.status()));
        }
        return result(res.json().await?);
    }
    Err(Error::Status(409))
}

fn result(mut v: Value) -> R<Value> {
    match v["result"].as_str() {
        Some("success") => Ok(v["arguments"].take()),
        Some(other) => Err(Error::Other(format!(
            "Transmission refused the request: {other}"
        ))),
        None => Err(Error::Parse("no result in the answer".into())),
    }
}

async fn test(c: Ctx) -> R<()> {
    call(&c, "session-get", json!({})).await.map(|_| ())
}

fn state(status: i64) -> &'static str {
    match status {
        0 => "paused",
        1 | 3 => "stalled",
        2 | 4 => "leeching",
        5 | 6 => "seeding",
        _ => "unknown",
    }
}

fn map(args: &Value, limit: usize, now_ms: f64) -> DownloadClientJobsAndStatus {
    let torrents: Vec<&Value> = args["torrents"].as_array().into_iter().flatten().collect();
    let down = torrents.iter().map(|t| num(&t["rateDownload"])).sum();
    let up = torrents.iter().map(|t| num(&t["rateUpload"])).sum();
    let paused = torrents
        .iter()
        .all(|t| state(num(&t["status"]) as i64) == "paused");
    let items = torrents
        .iter()
        .take(limit)
        .map(|t| {
            let progress = num(&t["percentDone"]);
            let done = progress >= 1.0;
            let labels: Vec<String> = t["labels"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|l| l.as_str().map(str::to_string))
                .collect();
            DownloadClientItem {
                id: text(&t["hashString"]),
                index: num(&t["queuePosition"]).max(0.0) as usize,
                name: text(&t["name"]),
                kind: "torrent".into(),
                size: num(&t["totalSize"]),
                sent: Some(num(&t["uploadedEver"])),
                received: Some(num(&t["downloadedEver"])),
                down_speed: (!done).then(|| num(&t["rateDownload"])),
                up_speed: Some(num(&t["rateUpload"])),
                time: if done {
                    (num(&t["doneDate"]) * 1000.0 - now_ms).min(-1.0)
                } else {
                    (num(&t["eta"]) * 1000.0).max(0.0)
                },
                added: Some(num(&t["addedDate"]) * 1000.0),
                state: state(num(&t["status"]) as i64).into(),
                progress,
                category: Some(labels),
            }
        })
        .collect();
    DownloadClientJobsAndStatus {
        status: DownloadClientStatus {
            paused,
            rates: Rates { down, up: Some(up) },
            types: vec!["torrent".into()],
        },
        items,
    }
}

async fn downloads(c: Ctx, q: DownloadsQuery) -> R<DownloadClientJobsAndStatus> {
    // Transmission can't limit how many torrents it returns.
    let args = call(&c, "torrent-get", json!({ "fields": FIELDS })).await?;
    Ok(map(
        &args,
        q.limit,
        chrono::Utc::now().timestamp_millis() as f64,
    ))
}

async fn all_ids(c: &Ctx) -> R<Vec<String>> {
    let args = call(c, "torrent-get", json!({ "fields": ["hashString"] })).await?;
    Ok(args["torrents"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| text(&t["hashString"]))
        .collect())
}

async fn action(c: Ctx, a: DownloadAction) -> R<()> {
    match a {
        DownloadAction::PauseQueue => {
            call(&c, "torrent-stop", json!({ "ids": all_ids(&c).await? })).await?
        }
        DownloadAction::ResumeQueue => {
            call(&c, "torrent-start", json!({ "ids": all_ids(&c).await? })).await?
        }
        DownloadAction::PauseItem { id } => {
            call(&c, "torrent-stop", json!({ "ids": [id] })).await?
        }
        DownloadAction::ResumeItem { id } => {
            call(&c, "torrent-start", json!({ "ids": [id] })).await?
        }
        DownloadAction::DeleteItem { id, from_disk } => {
            call(
                &c,
                "torrent-remove",
                json!({ "ids": [id], "delete-local-data": from_disk }),
            )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_torrent_get() {
        let args = json!({ "torrents": [
            { "hashString": "aaa", "name": "Leeching", "status": 4, "percentDone": 0.25, "totalSize": 400,
              "uploadedEver": 10, "downloadedEver": 100, "rateDownload": 1000, "rateUpload": 20, "eta": 12,
              "addedDate": 100, "doneDate": 0, "queuePosition": 0, "labels": ["linux"] },
            { "hashString": "bbb", "name": "Seeding", "status": 6, "percentDone": 1, "totalSize": 50,
              "uploadedEver": 75, "downloadedEver": 50, "rateDownload": 0, "rateUpload": 30, "eta": -1,
              "addedDate": 50, "doneDate": 1_000, "queuePosition": 1, "labels": [] }
        ]});
        let d = map(&args, 10, 1_500_000.0);
        assert_eq!(d.status.rates.down, 1000.0);
        assert_eq!(d.status.rates.up, Some(50.0));
        assert!(!d.status.paused);
        let a = &d.items[0];
        assert_eq!(
            (a.state.as_str(), a.time, a.down_speed),
            ("leeching", 12_000.0, Some(1000.0))
        );
        assert_eq!(a.category, Some(vec!["linux".to_string()]));
        let b = &d.items[1];
        assert_eq!(
            (b.state.as_str(), b.time, b.down_speed, b.index),
            ("seeding", -500_000.0, None, 1)
        );
        assert_eq!(state(1), "stalled");
        assert_eq!(map(&args, 1, 0.0).items.len(), 1);
    }

    #[test]
    fn rpc_results() {
        assert!(result(json!({ "result": "success", "arguments": { "x": 1 } })).is_ok());
        assert!(matches!(
            result(json!({ "result": "invalid argument" })),
            Err(Error::Other(_))
        ));
    }
}
