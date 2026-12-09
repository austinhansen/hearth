//! SABnzbd: usenet queue and history, pause/resume/delete.
//! Ported from Homarr's download-client/sabnzbd/sabnzbd-integration.ts.

use serde_json::Value;

use super::util::{num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("sabNzbd", |c| Box::pin(test(c)));
    r.downloads
        .insert("sabNzbd", |c, q| Box::pin(downloads(c, q)));
    r.download_action
        .insert("sabNzbd", |c, a| Box::pin(action(c, a)));
    r.stats.insert("sabNzbd", |c| Box::pin(stats(c)));
}

/// The headline numbers Homarr's stats widget shows for every download client.
pub fn download_stats(status: &DownloadClientStatus) -> Vec<Stat> {
    let mut out = vec![stat(
        "Download",
        format!("{}/s", super::util::bytes(status.rates.down)),
    )];
    if let Some(up) = status.rates.up {
        out.push(stat("Upload", format!("{}/s", super::util::bytes(up))));
    }
    out.push(stat("Paused", if status.paused { "Yes" } else { "No" }));
    out
}

/// GET `/api?mode=…` with the API key, as JSON.
async fn call(c: &Ctx, mode: &str, params: &[(&str, &str)]) -> R<Value> {
    let key = c.secret("apiKey")?;
    let req =
        c.get("/api")
            .query(params)
            .query(&[("output", "json"), ("mode", mode), ("apikey", key)]);
    let v: Value = c.json(req).await?;
    // SABnzbd answers 200 with `{"status": false, "error": "API Key Incorrect"}` for bad keys.
    if v["status"] == false
        && let Some(e) = v["error"].as_str()
    {
        return Err(if e.to_lowercase().contains("api key") {
            Error::Unauthorized
        } else {
            Error::Other(e.into())
        });
    }
    Ok(v)
}

async fn test(c: Ctx) -> R<()> {
    // The cheapest call that still needs the API key.
    call(&c, "translate", &[("value", "ping")])
        .await
        .map(|_| ())
}

fn queue_state(s: &str) -> &'static str {
    match s {
        "Queued" => "queued",
        "Paused" => "paused",
        _ => "downloading",
    }
}

fn history_state(s: &str) -> &'static str {
    match s {
        "Completed" => "completed",
        "Failed" => "failed",
        _ => "processing",
    }
}

/// "d:hh:mm:ss" (fields from the right) to milliseconds.
fn time_left_ms(s: &str) -> f64 {
    let mut parts = s
        .split(':')
        .rev()
        .map(|p| p.trim().parse::<f64>().unwrap_or(0.0));
    let secs = parts.next().unwrap_or(0.0);
    let mins = parts.next().unwrap_or(0.0);
    let hours = parts.next().unwrap_or(0.0);
    let days = parts.next().unwrap_or(0.0);
    ((days * 24.0 + hours) * 60.0 + mins) * 60_000.0 + secs * 1000.0
}

fn map(
    queue: &Value,
    history_slots: &[Value],
    limit: usize,
    now_ms: f64,
) -> R<DownloadClientJobsAndStatus> {
    let q = &queue["queue"];
    if !q.is_object() {
        return Err(Error::Parse("no queue in the answer".into()));
    }
    // SABnzbd's kbpersec is KiB/s.
    let down = (num(&q["kbpersec"]) * 1024.0).floor();
    let status = DownloadClientStatus {
        paused: q["paused"].as_bool().unwrap_or(false),
        rates: Rates { down, up: None },
        types: vec!["usenet".into()],
    };
    let category = |v: &Value| v.as_str().map(|s| vec![s.to_string()]);
    let mut items: Vec<DownloadClientItem> = q["slots"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| {
            let index = num(&s["index"]) as usize;
            DownloadClientItem {
                id: text(&s["nzo_id"]),
                index,
                name: text(&s["filename"]),
                kind: "usenet".into(),
                size: (num(&s["mb"]) * 1024.0 * 1024.0).ceil(),
                down_speed: Some(if index > 0 { 0.0 } else { down }),
                time: time_left_ms(s["timeleft"].as_str().unwrap_or("")),
                state: queue_state(s["status"].as_str().unwrap_or("")).into(),
                progress: num(&s["percentage"]) / 100.0,
                category: category(&s["cat"]),
                ..Default::default()
            }
        })
        .collect();
    items.extend(history_slots.iter().enumerate().map(|(index, s)| {
        let completed = num(&s["completed"]);
        DownloadClientItem {
            id: text(&s["nzo_id"]),
            index,
            name: text(&s["name"]),
            kind: "usenet".into(),
            size: num(&s["bytes"]),
            time: completed * 1000.0 - now_ms,
            added: Some((completed - num(&s["download_time"]) - num(&s["postproc_time"])) * 1000.0),
            state: history_state(s["status"].as_str().unwrap_or("")).into(),
            progress: 1.0,
            category: category(&s["category"]),
            ..Default::default()
        }
    }));
    items.truncate(limit);
    Ok(DownloadClientJobsAndStatus { status, items })
}

const ARCHIVED_HISTORY_PAGE_SIZE: usize = 100;
const MAX_ARCHIVED_HISTORY_PAGES: usize = 100;

fn slots(history: &Value) -> Vec<Value> {
    history["history"]["slots"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn is_processing(slot: &Value) -> bool {
    !matches!(slot["status"].as_str(), Some("Completed" | "Failed"))
}

/// Homarr's `getSabnzbdHistorySlotsAsync`: page through SABnzbd's archived history (100 slots
/// a page, at most 100 pages) until a page is short or entirely older than the window, then
/// list processing jobs first and finished jobs within the window newest first, without
/// repeating an `nzo_id`.
async fn history_with_archive<F, Fut>(
    active: Vec<Value>,
    window_days: u32,
    now_ms: f64,
    mut fetch_page: F,
) -> R<Vec<Value>>
where
    F: FnMut(usize, usize) -> Fut,
    Fut: std::future::Future<Output = R<Vec<Value>>>,
{
    let cutoff = (now_ms / 1000.0).floor() - f64::from(window_days) * 86_400.0;
    let mut archived = Vec::new();
    for page in 0..MAX_ARCHIVED_HISTORY_PAGES {
        let slots = fetch_page(
            page * ARCHIVED_HISTORY_PAGE_SIZE,
            ARCHIVED_HISTORY_PAGE_SIZE,
        )
        .await?;
        let done = slots.len() < ARCHIVED_HISTORY_PAGE_SIZE
            || slots.iter().all(|s| num(&s["completed"]) < cutoff);
        archived.extend(slots);
        if done {
            break;
        }
    }
    let mut finished: Vec<Value> = active
        .iter()
        .chain(&archived)
        .filter(|s| !is_processing(s) && num(&s["completed"]) >= cutoff)
        .cloned()
        .collect();
    finished.sort_by(|a, b| num(&b["completed"]).total_cmp(&num(&a["completed"])));
    let mut seen = std::collections::HashSet::new();
    Ok(active
        .into_iter()
        .filter(is_processing)
        .chain(finished)
        .filter(|s| seen.insert(text(&s["nzo_id"])))
        .collect())
}

async fn downloads(c: Ctx, q: DownloadsQuery) -> R<DownloadClientJobsAndStatus> {
    let limit = q.limit.to_string();
    let params = [("limit", limit.as_str())];
    let (queue, history) =
        tokio::try_join!(call(&c, "queue", &params), call(&c, "history", &params))?;
    let now = chrono::Utc::now().timestamp_millis() as f64;
    let mut history_slots = slots(&history);
    if q.include_archived_history {
        let days = q.history_window_days.max(1);
        history_slots = history_with_archive(history_slots, days, now, |start, limit| {
            let c = c.clone();
            async move {
                let (start, limit) = (start.to_string(), limit.to_string());
                let page = call(
                    &c,
                    "history",
                    &[("archive", "1"), ("start", &start), ("limit", &limit)],
                )
                .await?;
                Ok(slots(&page))
            }
        })
        .await?;
    }
    map(&queue, &history_slots, q.limit, now)
}

async fn action(c: Ctx, a: DownloadAction) -> R<()> {
    match a {
        DownloadAction::PauseQueue => call(&c, "pause", &[]).await?,
        DownloadAction::ResumeQueue => call(&c, "resume", &[]).await?,
        DownloadAction::PauseItem { id } => {
            call(&c, "queue", &[("name", "pause"), ("value", &id)]).await?
        }
        DownloadAction::ResumeItem { id } => {
            call(&c, "queue", &[("name", "resume"), ("value", &id)]).await?
        }
        DownloadAction::DeleteItem { id, from_disk } => {
            // Homarr deletes unfinished jobs from the queue and finished ones from the history.
            // The action doesn't carry the progress, so look the job up in the queue.
            let queue = call(&c, "queue", &[("nzo_ids", &id)]).await?;
            let in_queue = queue["queue"]["slots"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|s| s["nzo_id"] == id.as_str());
            let mode = if in_queue { "queue" } else { "history" };
            call(
                &c,
                mode,
                &[
                    ("name", "delete"),
                    ("archive", if from_disk { "0" } else { "1" }),
                    ("value", &id),
                    ("del_files", if from_disk { "1" } else { "0" }),
                ],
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
    Ok(download_stats(&data.status))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn maps_queue_and_history() {
        let queue = json!({ "queue": {
            "paused": false, "kbpersec": "1024.5",
            "slots": [
                { "status": "Downloading", "index": 0, "mb": "100.5", "filename": "Ubuntu", "cat": "software",
                  "timeleft": "0:01:30", "percentage": "42", "nzo_id": "SABnzbd_nzo_1" },
                { "status": "Queued", "index": 1, "mb": "10", "filename": "Other", "cat": "*",
                  "timeleft": "1:02:00:00", "percentage": "0", "nzo_id": "SABnzbd_nzo_2" }
            ]
        }});
        let history = json!({ "history": { "slots": [
            { "category": "tv", "download_time": 60, "status": "Completed", "completed": 1_700_000_000,
              "nzo_id": "SABnzbd_nzo_3", "postproc_time": 40, "name": "Done", "bytes": 5000 }
        ]}});
        let now = 1_700_000_100_000.0;
        let d = map(&queue, &slots(&history), 10, now).unwrap();
        assert!(!d.status.paused);
        assert_eq!(d.status.rates.down, (1024.5f64 * 1024.0).floor());
        assert_eq!(d.items.len(), 3);
        let a = &d.items[0];
        assert_eq!(
            (a.state.as_str(), a.time, a.progress),
            ("downloading", 90_000.0, 0.42)
        );
        assert_eq!(a.size, (100.5f64 * 1024.0 * 1024.0).ceil());
        assert_eq!(a.down_speed, Some(d.status.rates.down));
        assert_eq!(d.items[1].state, "queued");
        assert_eq!(d.items[1].down_speed, Some(0.0));
        assert_eq!(d.items[1].time, (26.0 * 3600.0) * 1000.0);
        let h = &d.items[2];
        assert_eq!(
            (h.state.as_str(), h.progress, h.time),
            ("completed", 1.0, -100_000.0)
        );
        assert_eq!(h.added, Some((1_700_000_000.0 - 100.0) * 1000.0));
        assert_eq!(h.category, Some(vec!["tv".to_string()]));

        let limited = map(&queue, &slots(&history), 2, now).unwrap();
        assert_eq!(limited.items.len(), 2);
    }

    #[test]
    fn states() {
        assert_eq!(history_state("Extracting"), "processing");
        assert_eq!(history_state("Failed"), "failed");
        assert_eq!(queue_state("Paused"), "paused");
    }

    #[test]
    fn stats_from_status() {
        let s = DownloadClientStatus {
            paused: true,
            rates: Rates {
                down: 2048.0,
                up: None,
            },
            types: vec![],
        };
        let st = download_stats(&s);
        assert_eq!(st.len(), 2);
        assert_eq!(st[0].value, "2.0 KB/s");
        assert_eq!(st[1].value, "Yes");
    }

    // Ported from Homarr's sabnzbd-history.spec.ts.
    const NOW: f64 = 1_786_320_000_000.0; // 2026-08-10 UTC

    fn slot(id: &str, days_ago: u32) -> Value {
        json!({
            "category": "test", "download_time": 60, "status": "Completed",
            "completed": (NOW / 1000.0) as i64 - i64::from(days_ago) * 86_400,
            "nzo_id": id, "postproc_time": 30, "name": id, "bytes": 1000,
        })
    }

    fn ids(v: &[Value]) -> Vec<String> {
        v.iter().map(|s| text(&s["nzo_id"])).collect()
    }

    /// Runs the merge with pages from `pages` (the last one repeats); returns the result and
    /// the (start, limit) of every request.
    async fn run(
        active: Vec<Value>,
        days: u32,
        pages: Vec<Vec<Value>>,
    ) -> (Vec<Value>, Vec<(usize, usize)>) {
        let calls = std::cell::RefCell::new(Vec::new());
        let out = history_with_archive(active, days, NOW, |start, limit| {
            calls.borrow_mut().push((start, limit));
            let n = calls.borrow().len() - 1;
            let page = pages[n.min(pages.len() - 1)].clone();
            async move { Ok(page) }
        })
        .await
        .unwrap();
        (out, calls.into_inner())
    }

    #[tokio::test]
    async fn merges_filters_sorts_and_dedupes() {
        let (out, _) = run(
            vec![slot("active", 1), slot("duplicate", 3)],
            10,
            vec![vec![
                slot("archived", 2),
                slot("duplicate", 3),
                slot("expired", 11),
            ]],
        )
        .await;
        assert_eq!(ids(&out), ["active", "archived", "duplicate"]);
    }

    #[tokio::test]
    async fn includes_the_exact_cutoff() {
        for days in [1, 2, 7, 14, 28] {
            let (out, _) = run(
                vec![],
                days,
                vec![vec![slot("inside", days), slot("outside", days + 1)]],
            )
            .await;
            assert_eq!(ids(&out), ["inside"], "{days} days");
        }
    }

    #[tokio::test]
    async fn requests_another_page_when_full() {
        let first = (0..100).map(|i| slot(&format!("p1-{i}"), 1)).collect();
        let (_, calls) = run(vec![], 10, vec![first, vec![slot("page-2", 2)]]).await;
        assert_eq!(calls, [(0, 100), (100, 100)]);
    }

    #[tokio::test]
    async fn stops_after_a_full_page_outside_the_window() {
        let expired = (0..100).map(|i| slot(&format!("e-{i}"), 11)).collect();
        let (_, calls) = run(vec![], 10, vec![expired]).await;
        assert_eq!(calls.len(), 1);
    }

    #[tokio::test]
    async fn stops_after_a_partial_page() {
        let (_, calls) = run(vec![], 10, vec![vec![slot("archived", 1)]]).await;
        assert_eq!(calls.len(), 1);
    }

    #[tokio::test]
    async fn keeps_processing_jobs_first() {
        let mut processing = slot("processing", 0);
        processing["status"] = json!("Extracting");
        processing["completed"] = json!(0);
        let (out, _) = run(
            vec![processing, slot("expired", 8)],
            7,
            vec![vec![slot("archived", 1)]],
        )
        .await;
        assert_eq!(ids(&out), ["processing", "archived"]);
    }

    #[tokio::test]
    async fn bounds_requests() {
        let recent = (0..100).map(|i| slot(&format!("r-{i}"), 1)).collect();
        let (_, calls) = run(vec![], 7, vec![recent]).await;
        assert_eq!(calls.len(), 100);
        assert_eq!(calls.last(), Some(&(9900, 100)));
    }
}
