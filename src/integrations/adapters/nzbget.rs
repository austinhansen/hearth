//! NZBGet: usenet queue and history over JSON-RPC, pause/resume/delete.
//! Ported from Homarr's download-client/nzbget/nzbget-integration.ts.

use serde_json::{Value, json};

use super::util::{num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("nzbGet", |c| Box::pin(test(c)));
    r.downloads
        .insert("nzbGet", |c, q| Box::pin(downloads(c, q)));
    r.download_action
        .insert("nzbGet", |c, a| Box::pin(action(c, a)));
    r.stats.insert("nzbGet", |c| Box::pin(stats(c)));
}

/// Call a JSON-RPC method on `/jsonrpc` with basic auth and return its `result`.
async fn call(c: &Ctx, method: &str, params: Value) -> R<Value> {
    let req = c
        .post("/jsonrpc")
        .basic_auth(c.secret("username")?, Some(c.secret("password")?))
        .json(&json!({ "method": method, "params": params }));
    let mut v: Value = c.json(req).await?;
    if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
        return Err(Error::Other(format!(
            "NZBGet refused {method}: {}",
            text(&e["message"])
        )));
    }
    Ok(v["result"].take())
}

async fn test(c: Ctx) -> R<()> {
    call(&c, "version", json!([])).await.map(|_| ())
}

fn queue_state(s: &str) -> &'static str {
    match s {
        "QUEUED" => "queued",
        "PAUSED" => "paused",
        _ => "downloading",
    }
}

fn history_state(s: &str) -> &'static str {
    match s {
        "FAILURE" => "failed",
        "SUCCESS" => "completed",
        _ => "processing",
    }
}

/// NZBGet splits 64-bit sizes into two 32-bit halves.
fn size(v: &Value, lo: &str, hi: &str) -> f64 {
    num(&v[lo]) + num(&v[hi]) * 4_294_967_296.0
}

fn map(
    groups: &Value,
    history: &Value,
    status: &Value,
    limit: usize,
    now_secs: f64,
) -> DownloadClientJobsAndStatus {
    let rate = num(&status["DownloadRate"]);
    let st = DownloadClientStatus {
        paused: status["DownloadPaused"].as_bool().unwrap_or(false),
        rates: Rates {
            down: rate,
            up: None,
        },
        types: vec!["usenet".into()],
    };
    let category = |v: &Value| v.as_str().map(|s| vec![s.to_string()]);
    let mut items: Vec<DownloadClientItem> = groups
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| {
            // Remaining bytes over bytes per millisecond.
            let time = size(f, "RemainingSizeLo", "RemainingSizeHi") / (rate / 1000.0);
            let total_mb = num(&f["FileSizeMB"]);
            DownloadClientItem {
                id: text(&f["NZBID"]),
                index: num(&f["MaxPriority"]).max(0.0) as usize,
                name: text(&f["NZBName"]),
                kind: "usenet".into(),
                size: size(f, "FileSizeLo", "FileSizeHi"),
                down_speed: Some(if num(&f["ActiveDownloads"]) > 0.0 {
                    rate
                } else {
                    0.0
                }),
                time: if time.is_finite() { time } else { 0.0 },
                added: Some((now_secs - num(&f["DownloadTimeSec"])) * 1000.0),
                state: queue_state(f["Status"].as_str().unwrap_or("")).into(),
                progress: if total_mb > 0.0 {
                    num(&f["DownloadedSizeMB"]) / total_mb
                } else {
                    0.0
                },
                category: category(&f["Category"]),
                ..Default::default()
            }
        })
        .collect();
    items.extend(
        history
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(index, f)| {
                let at = num(&f["HistoryTime"]);
                DownloadClientItem {
                    id: text(&f["NZBID"]),
                    index,
                    name: text(&f["Name"]),
                    kind: "usenet".into(),
                    size: size(f, "FileSizeLo", "FileSizeHi"),
                    // Negative: time since it finished (Homarr's NZBGet port has the sign flipped).
                    time: (at - now_secs) * 1000.0,
                    added: Some((at - num(&f["DownloadTimeSec"])) * 1000.0),
                    state: history_state(f["ScriptStatus"].as_str().unwrap_or("")).into(),
                    progress: 1.0,
                    category: category(&f["Category"]),
                    ..Default::default()
                }
            }),
    );
    items.truncate(limit);
    DownloadClientJobsAndStatus { status: st, items }
}

async fn downloads(c: Ctx, q: DownloadsQuery) -> R<DownloadClientJobsAndStatus> {
    let (groups, history, status) = tokio::try_join!(
        call(&c, "listgroups", json!([])),
        call(&c, "history", json!([])),
        call(&c, "status", json!([]))
    )?;
    Ok(map(
        &groups,
        &history,
        &status,
        q.limit,
        chrono::Utc::now().timestamp() as f64,
    ))
}

fn parse_id(id: &str) -> R<i64> {
    id.parse()
        .map_err(|_| Error::Other("That download isn't one NZBGet knows.".into()))
}

async fn action(c: Ctx, a: DownloadAction) -> R<()> {
    match a {
        DownloadAction::PauseQueue => call(&c, "pausedownload", json!([])).await?,
        DownloadAction::ResumeQueue => call(&c, "resumedownload", json!([])).await?,
        DownloadAction::PauseItem { id } => {
            call(&c, "editqueue", json!(["GroupPause", "", [parse_id(&id)?]])).await?
        }
        DownloadAction::ResumeItem { id } => {
            call(
                &c,
                "editqueue",
                json!(["GroupResume", "", [parse_id(&id)?]]),
            )
            .await?
        }
        DownloadAction::DeleteItem { id, from_disk } => {
            let nzb = parse_id(&id)?;
            // The action doesn't carry the progress Homarr branches on, so check whether the
            // job is still in the queue: queued jobs are group deletes, finished ones history deletes.
            let groups = call(&c, "listgroups", json!([])).await?;
            let queued = groups
                .as_array()
                .into_iter()
                .flatten()
                .any(|g| num(&g["NZBID"]) as i64 == nzb);
            if from_disk && queued {
                let files = call(&c, "listfiles", json!([0, 0, nzb])).await?;
                let ids: Vec<i64> = files
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|f| num(&f["ID"]) as i64)
                    .collect();
                if !ids.is_empty() {
                    call(&c, "editqueue", json!(["FileDelete", "", ids])).await?;
                }
            }
            let command = if queued {
                "GroupFinalDelete"
            } else {
                "HistoryFinalDelete"
            };
            call(&c, "editqueue", json!([command, "", [nzb]])).await?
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
    fn maps_groups_and_history() {
        let groups = json!([{
            "Status": "DOWNLOADING", "NZBID": 12, "MaxPriority": 0, "NZBName": "Some.Show.S01E01",
            "FileSizeLo": 1000, "FileSizeHi": 1, "ActiveDownloads": 2,
            "RemainingSizeLo": 500_000, "RemainingSizeHi": 0, "DownloadTimeSec": 60,
            "Category": "tv", "DownloadedSizeMB": 1024, "FileSizeMB": 4096
        }, {
            "Status": "PAUSED", "NZBID": 13, "MaxPriority": 0, "NZBName": "Paused",
            "FileSizeLo": 10, "FileSizeHi": 0, "ActiveDownloads": 0,
            "RemainingSizeLo": 10, "RemainingSizeHi": 0, "DownloadTimeSec": 0,
            "Category": "", "DownloadedSizeMB": 0, "FileSizeMB": 0
        }]);
        let history = json!([{
            "ScriptStatus": "SUCCESS", "NZBID": 9, "Name": "Old", "FileSizeLo": 42, "FileSizeHi": 0,
            "HistoryTime": 1_000, "DownloadTimeSec": 100, "Category": "movies"
        }]);
        let status = json!({ "DownloadPaused": false, "DownloadRate": 250_000 });
        let d = map(&groups, &history, &status, 10, 1_100.0);
        assert_eq!(d.status.rates.down, 250_000.0);
        assert_eq!(d.items.len(), 3);
        let a = &d.items[0];
        assert_eq!(a.id, "12");
        assert_eq!(a.size, 1000.0 + 4_294_967_296.0);
        assert_eq!(a.time, 2000.0);
        assert_eq!(a.progress, 0.25);
        assert_eq!(a.down_speed, Some(250_000.0));
        assert_eq!(a.added, Some(1_040_000.0));
        let p = &d.items[1];
        assert_eq!(
            (p.state.as_str(), p.progress, p.down_speed),
            ("paused", 0.0, Some(0.0))
        );
        let h = &d.items[2];
        assert_eq!(
            (h.state.as_str(), h.time, h.added),
            ("completed", -100_000.0, Some(900_000.0))
        );
    }

    #[test]
    fn zero_rate_means_unknown_time() {
        let groups =
            json!([{ "Status": "QUEUED", "NZBID": 1, "RemainingSizeLo": 10, "FileSizeMB": 1 }]);
        let d = map(
            &groups,
            &json!([]),
            &json!({ "DownloadPaused": true, "DownloadRate": 0 }),
            10,
            0.0,
        );
        assert_eq!(d.items[0].time, 0.0);
        assert_eq!(d.items[0].state, "queued");
        assert!(d.status.paused);
    }
}
