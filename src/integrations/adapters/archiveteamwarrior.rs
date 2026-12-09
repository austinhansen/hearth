//! ArchiveTeam Warrior: project, runner status, bandwidth and jobs.
//! Ported from Homarr's archive-team-warrior/archive-team-warrior-integration.ts.
//!
//! The Warrior has no REST API: its web UI listens to a SockJS stream of seesaw events.
//! Homarr opens the WebSocket transport and collects events for 2.5 seconds; Hearth reads
//! the same SockJS session over the `xhr_streaming` transport (plain HTTP, no WebSocket
//! client needed) for the same time and folds the events into one snapshot.
//!
//! Extra `status` `{}` → Homarr's `ArchiveTeamWarriorStatus`.

use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};

use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("archiveTeamWarrior", |c| Box::pin(test(c)));
    r.extra
        .insert(("archiveTeamWarrior", "status"), |c, _| Box::pin(status(c)));
    r.stats.insert("archiveTeamWarrior", |c| Box::pin(stats(c)));
}

/// Homarr's Warrior stats metrics: the job counts of the status.
const STATS: &[(&str, &str)] = &[
    ("running", "Running"),
    ("completed", "Completed"),
    ("failed", "Failed"),
];

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    Ok(count_metrics(&status(c).await?["counts"], STATS))
}

const SNAPSHOT_TIME: Duration = Duration::from_millis(2500);

async fn test(c: Ctx) -> R<()> {
    c.ok(c.authed(Method::GET, "/index.html")?).await
}

fn random_id() -> String {
    let mut b = [0u8; 8];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

async fn status(c: Ctx) -> R<Value> {
    // Like Homarr, load the page first (this also surfaces a wrong password clearly).
    c.ok(c.authed(Method::GET, "/index.html")?).await?;
    let server = chrono::Utc::now().timestamp_millis() % 1000;
    let path = format!("/{server}/{}/xhr_streaming", random_id());
    let mut res = send(
        c.authed(Method::POST, &path)?
            .timeout(SNAPSHOT_TIME + Duration::from_secs(5)),
    )
    .await?;
    let mut snap = Snapshot::default();
    let mut buf = String::new();
    let deadline = tokio::time::Instant::now() + SNAPSHOT_TIME;
    // Stops when the stream ends, fails, or the time is up, keeping what arrived.
    while let Ok(Ok(Some(bytes))) = tokio::time::timeout_at(deadline, res.chunk()).await {
        buf.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(i) = buf.find('\n') {
            let line: String = buf.drain(..=i).collect();
            for frame in parse_sockjs(line.trim_end()) {
                snap.apply(&frame);
            }
        }
    }
    Ok(snap.finish())
}

/// SockJS frames: `o` open, `h` heartbeat, `a[...]` a batch of JSON-encoded messages.
pub fn parse_sockjs(raw: &str) -> Vec<Value> {
    let Some(rest) = raw.strip_prefix('a') else {
        return Vec::new();
    };
    let Ok(Value::Array(messages)) = serde_json::from_str::<Value>(rest) else {
        return Vec::new();
    };
    messages
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|m| serde_json::from_str::<Value>(m).ok())
        .filter(|f| f["event_name"].is_string())
        .collect()
}

pub fn display_status(s: Option<&str>) -> String {
    match s {
        None | Some("") => "Unknown".into(),
        Some("RUNNING_PROJECT") => "Running".into(),
        Some("STOPPED") => "Stopped".into(),
        Some("IDLE") => "Idle".into(),
        Some(other) => other
            .replace('_', " ")
            .to_lowercase()
            .split(' ')
            .map(|w| {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect::<String>())
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn item_status(s: Option<&str>) -> &'static str {
    match s.map(str::to_lowercase).as_deref() {
        None | Some("running") | Some("running_project") => "running",
        Some("completed") => "completed",
        Some("failed") | Some("fail") => "failed",
        Some("canceled") | Some("cancel") => "canceled",
        _ => "unknown",
    }
}

/// "Item a\0b\0c" → "a + 2 more", at most 80 characters.
pub fn item_name(name: &str) -> String {
    let cleaned = name
        .strip_prefix("Item ")
        .or_else(|| name.strip_prefix("item "))
        .unwrap_or(name);
    let parts: Vec<&str> = cleaned.split('\0').filter(|p| !p.is_empty()).collect();
    let Some(first) = parts.first() else {
        return "Item".into();
    };
    let label = if parts.len() == 1 {
        first.to_string()
    } else {
        format!("{first} + {} more", parts.len() - 1)
    };
    if label.chars().count() <= 80 {
        label
    } else {
        format!("{}...", label.chars().take(77).collect::<String>())
    }
}

fn map_item(i: &Value) -> Option<(String, Value)> {
    let id = i["id"].as_str()?.to_string();
    let mut item = json!({
        "id": id,
        "name": item_name(i["name"].as_str()?),
        "status": item_status(i["status"].as_str()),
        "project": i["project"],
    });
    if let Some(t) = i["start_time"].as_f64() {
        item["startTime"] = t.into();
    }
    Some((id, item))
}

#[derive(Default)]
pub struct Snapshot {
    status: Option<String>,
    runner_status: Option<String>,
    selected_project: Value,
    broadcast_message: Value,
    project: Value,
    bandwidth: Value,
    /// In arrival order, like Homarr's Map.
    items: Vec<(String, Value)>,
}

impl Snapshot {
    fn upsert(&mut self, (id, item): (String, Value)) {
        match self.items.iter_mut().find(|(k, _)| *k == id) {
            Some(slot) => slot.1 = item,
            None => self.items.push((id, item)),
        }
    }

    pub fn apply(&mut self, frame: &Value) {
        let m = &frame["message"];
        match frame["event_name"].as_str().unwrap_or("") {
            "warrior.status" => {
                if let Some(s) = m["status"].as_str() {
                    self.status = Some(display_status(Some(s)));
                }
            }
            "warrior.project_selected"
                if m.get("project")
                    .is_some_and(|p| p.is_string() || p.is_null()) =>
            {
                self.selected_project = m["project"].clone();
            }
            "warrior.broadcast_message"
                if m.get("message")
                    .is_some_and(|p| p.is_string() || p.is_null()) =>
            {
                self.broadcast_message = m["message"].clone();
            }
            "runner.status" => {
                if let Some(s) = m["status"].as_str() {
                    self.runner_status = Some(display_status(Some(s)));
                }
            }
            "project.refresh" if m.is_object() || m.is_null() => {
                let p = &m["project"];
                self.project = if p.is_object() {
                    json!({
                        "id": p["project_id"].as_i64().map(|n| n.to_string()),
                        "title": p["title"].as_str().unwrap_or("Unknown Project"),
                    })
                } else {
                    Value::Null
                };
                if let Some(s) = m["status"].as_str().filter(|s| !s.is_empty()) {
                    self.runner_status = Some(display_status(Some(s)));
                }
                for i in m["items"].as_array().into_iter().flatten() {
                    if let Some(item) = map_item(i) {
                        self.upsert(item);
                    }
                }
            }
            "pipeline.start_item" => {
                if let Some(item) = map_item(&m["item"]) {
                    self.upsert(item);
                }
            }
            e @ ("item.complete" | "item.fail" | "item.cancel") => {
                let status = match e {
                    "item.complete" => "completed",
                    "item.fail" => "failed",
                    _ => "canceled",
                };
                if let Some(id) = m["item_id"].as_str()
                    && let Some((_, item)) = self.items.iter_mut().find(|(k, _)| k == id)
                {
                    item["status"] = status.into();
                }
            }
            "bandwidth" if m.is_object() => self.bandwidth = m.clone(),
            _ => {}
        }
    }

    pub fn finish(self) -> Value {
        let items: Vec<Value> = self.items.into_iter().map(|(_, v)| v).collect();
        let count = |s: &str| items.iter().filter(|i| i["status"] == s).count();
        json!({
            "status": self.status.unwrap_or_else(|| "Unknown".into()),
            "runnerStatus": self.runner_status,
            "project": self.project,
            "selectedProject": self.selected_project,
            "broadcastMessage": self.broadcast_message,
            "bandwidth": self.bandwidth,
            "counts": {
                "running": count("running"),
                "completed": count("completed"),
                "failed": count("failed"),
                "canceled": count("canceled"),
            },
            "items": items,
            "updatedAt": chrono::Utc::now().to_rfc3339(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(event: &str, message: Value) -> String {
        let inner = json!({ "event_name": event, "message": message }).to_string();
        format!("a{}", json!([inner]))
    }

    #[test]
    fn folds_events_into_a_snapshot() {
        let mut s = Snapshot::default();
        assert!(parse_sockjs("o").is_empty() && parse_sockjs("h").is_empty());
        let lines = [
            frame("warrior.status", json!({ "status": "RUNNING_PROJECT" })),
            frame("warrior.project_selected", json!({ "project": "urlteam2" })),
            frame(
                "warrior.broadcast_message",
                json!({ "message": "Thanks for helping!" }),
            ),
            frame(
                "project.refresh",
                json!({
                    "project": { "project_id": 7, "title": "URLTeam 2" },
                    "status": "RUNNING",
                    "items": [{ "id": "i1", "name": "Item abc\u{0}def\u{0}ghi", "status": "running", "start_time": 1700000000 }]
                }),
            ),
            frame(
                "pipeline.start_item",
                json!({ "item": { "id": "i2", "name": "Item xyz" } }),
            ),
            frame("item.complete", json!({ "item_id": "i1" })),
            frame(
                "bandwidth",
                json!({ "received": 1000, "sent": 50, "receiving": 2048, "sending": 12 }),
            ),
        ];
        for l in &lines {
            for f in parse_sockjs(l) {
                s.apply(&f);
            }
        }
        let v = s.finish();
        assert_eq!(v["status"], "Running");
        assert_eq!(v["runnerStatus"], "Running");
        assert_eq!(v["project"], json!({ "id": "7", "title": "URLTeam 2" }));
        assert_eq!(v["selectedProject"], "urlteam2");
        assert_eq!(v["broadcastMessage"], "Thanks for helping!");
        assert_eq!(v["items"][0]["name"], "abc + 2 more");
        assert_eq!(v["items"][0]["status"], "completed");
        assert_eq!(v["items"][1]["name"], "xyz");
        assert_eq!(
            v["counts"],
            json!({ "running": 1, "completed": 1, "failed": 0, "canceled": 0 })
        );
        assert_eq!(v["bandwidth"]["receiving"], 2048);
        let stats = count_metrics(&v["counts"], STATS);
        let got: Vec<_> = stats
            .iter()
            .map(|m| (m.key.as_str(), m.label.as_str(), m.raw.clone()))
            .collect();
        assert_eq!(
            got,
            [
                ("running", "Running", Some(json!(1.0))),
                ("completed", "Completed", Some(json!(1.0))),
                ("failed", "Failed", Some(json!(0.0))),
            ]
        );
    }

    #[test]
    fn formats_statuses_and_names() {
        assert_eq!(display_status(Some("STARTING_PROJECT")), "Starting Project");
        assert_eq!(display_status(None), "Unknown");
        assert_eq!(item_name(""), "Item");
        assert_eq!(item_name(&"x".repeat(100)).len(), 80);
    }
}
