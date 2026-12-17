//! Dockhand: container, stack, image and volume totals for the Stats widget, and recent
//! activity for the notifications widget. Ported from Homarr's
//! dockhand/dockhand-integration.ts and dockhand-types.ts.
//!
//! Sends the API key as a bearer token when one is set, and nothing otherwise (Dockhand's
//! authentication is optional); `c.authed` picks the mode from the secrets that are set.

use std::collections::HashMap;
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::Method;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::util::{bytes, thousands};
use crate::integrations::*;

/// Dockhand waits up to 5 s per environment for Docker and 10 s per list call, in parallel.
const STATS_TIMEOUT: Duration = Duration::from_secs(20);
const TIMEOUT: Duration = Duration::from_secs(10);
const ACTIVITY_LIMIT: &str = "50";

pub fn register(r: &mut Registry) {
    r.test.insert("dockhand", |c| Box::pin(test(c)));
    r.stats.insert("dockhand", |c| Box::pin(stats(c)));
    r.notifications
        .insert("dockhand", |c| Box::pin(notifications(c)));
}

#[derive(Deserialize)]
struct Environment {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Containers {
    total: f64,
    running: f64,
    stopped: f64,
    unhealthy: f64,
    pending_updates: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Images {
    total: f64,
    total_size: f64,
}

#[derive(Deserialize)]
struct Volumes {
    total: f64,
}

#[derive(Deserialize)]
struct Stacks {
    total: f64,
    running: f64,
}

#[derive(Deserialize)]
struct EnvironmentStats {
    #[serde(default)]
    online: Option<bool>,
    containers: Containers,
    images: Images,
    volumes: Volumes,
    stacks: Stacks,
}

#[derive(Deserialize)]
struct Activity {
    events: Vec<Event>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    id: i64,
    #[serde(default)]
    environment_id: Option<i64>,
    #[serde(default)]
    container_name: Option<String>,
    #[serde(default)]
    image: Option<String>,
    action: String,
    timestamp: String,
}

async fn get<T: DeserializeOwned>(c: &Ctx, req: reqwest::RequestBuilder) -> R<T> {
    let v: serde_json::Value = c.json(req).await?;
    serde_json::from_value(v).map_err(|e| Error::Parse(format!("Invalid Dockhand response: {e}")))
}

async fn environments(c: &Ctx) -> R<Vec<Environment>> {
    get(
        c,
        c.authed(Method::GET, "/api/environments")?.timeout(TIMEOUT),
    )
    .await
}

/// Environments need a valid token when Dockhand's authentication is on.
async fn test(c: Ctx) -> R<()> {
    environments(&c).await.map(|_| ())
}

/// Homarr's `DockhandStats`. Offline environments report zeroed counts, so only reachable
/// ones are summed; the totals are `None` when no environment is reachable.
#[derive(Debug, PartialEq)]
struct Summary {
    environments: usize,
    environments_online: usize,
    /// In metric order: running, stopped, unhealthy and all containers, updates, running
    /// stacks, stacks, images, image bytes, volumes.
    totals: Option<[f64; 10]>,
}

fn map_stats(envs: &[EnvironmentStats]) -> Summary {
    let online: Vec<&EnvironmentStats> = envs.iter().filter(|e| e.online == Some(true)).collect();
    let totals = (!online.is_empty()).then(|| {
        let mut t = [0.0; 10];
        for e in &online {
            let row = [
                e.containers.running,
                e.containers.stopped,
                e.containers.unhealthy,
                e.containers.total,
                e.containers.pending_updates,
                e.stacks.running,
                e.stacks.total,
                e.images.total,
                e.images.total_size,
                e.volumes.total,
            ];
            for (sum, n) in t.iter_mut().zip(row) {
                *sum += n;
            }
        }
        t
    });
    Summary {
        environments: envs.len(),
        environments_online: online.len(),
        totals,
    }
}

/// Homarr's twelve metrics, with the same labels; the container, stack, image and volume
/// ones are left out when no environment is reachable.
fn stat_list(s: &Summary) -> Vec<Stat> {
    const LABELS: [&str; 10] = [
        "Running containers",
        "Stopped containers",
        "Unhealthy containers",
        "Containers",
        "Updates available",
        "Running stacks",
        "Stacks",
        "Images",
        "Image disk usage",
        "Volumes",
    ];
    let mut out: Vec<Stat> = s
        .totals
        .iter()
        .flat_map(|t| {
            LABELS.iter().zip(t).enumerate().map(|(i, (label, n))| {
                let value = if i == 8 { bytes(*n) } else { thousands(*n) };
                stat(*label, value)
            })
        })
        .collect();
    out.push(stat("Environments online", s.environments_online));
    out.push(stat("Environments", s.environments));
    out
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let req = c
        .authed(Method::GET, "/api/dashboard/stats")?
        .timeout(STATS_TIMEOUT);
    let envs: Vec<EnvironmentStats> = get(&c, req).await?;
    Ok(stat_list(&map_stats(&envs)))
}

/// Dockhand records event times in UTC, but its database may return them without a zone
/// ("2026-01-01 12:00:00.000").
fn parse_timestamp(value: &str) -> Option<DateTime<Utc>> {
    let has_zone = value.ends_with(['z', 'Z']) || {
        let b = value.as_bytes();
        let tail = |n: usize| b.len() >= n && matches!(b[b.len() - n], b'+' | b'-');
        let digits = |s: &[u8]| s.iter().all(u8::is_ascii_digit);
        (tail(6)
            && digits(&b[b.len() - 5..b.len() - 3])
            && b[b.len() - 3] == b':'
            && digits(&b[b.len() - 2..]))
            || (tail(5) && digits(&b[b.len() - 4..]))
    };
    let s = if has_zone {
        value.to_string()
    } else {
        format!("{}Z", value.replacen(' ', "T", 1))
    };
    DateTime::parse_from_rfc3339(&s)
        .or_else(|_| DateTime::parse_from_str(&s, "%Y-%m-%dT%H:%M:%S%.f%z"))
        .map(|d| d.with_timezone(&Utc))
        .ok()
}

fn map_events(href: &str, activity: Activity, envs: &[Environment]) -> Vec<Notification> {
    let names: HashMap<i64, &str> = envs.iter().map(|e| (e.id, e.name.as_str())).collect();
    activity
        .events
        .into_iter()
        .map(|e| {
            let env = e.environment_id.and_then(|id| names.get(&id).copied());
            let subject = e
                .container_name
                .as_deref()
                .or(e.image.as_deref())
                .unwrap_or("—");
            let body: Vec<&str> = [e.image.as_deref(), env]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect();
            Notification {
                id: e.id.to_string(),
                revision: None,
                time: parse_timestamp(&e.timestamp),
                title: format!("{subject}: {}", e.action),
                body: body.join(" · "),
                href: Some(href.to_string()),
            }
        })
        .collect()
}

async fn notifications(c: Ctx) -> R<Vec<Notification>> {
    let activity = async {
        let req = c
            .authed(Method::GET, "/api/activity")?
            .query(&[("limit", ACTIVITY_LIMIT)])
            .timeout(TIMEOUT);
        get::<Activity>(&c, req).await
    };
    let (activity, envs) = tokio::join!(activity, environments(&c));
    Ok(map_events(&c.external_url("/activity"), activity?, &envs?))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn env(id: i64, online: Option<bool>, running: f64) -> serde_json::Value {
        json!({
            "id": id, "name": format!("env{id}"), "online": online,
            "containers": { "total": running + 2.0, "running": running, "stopped": 2, "unhealthy": 1, "pendingUpdates": 3 },
            "images": { "total": 10, "totalSize": 1_073_741_824u64 },
            "volumes": { "total": 4 },
            "stacks": { "total": 5, "running": 4 }
        })
    }

    #[test]
    fn sums_only_online_environments() {
        let envs: Vec<EnvironmentStats> = serde_json::from_value(json!([
            env(1, Some(true), 7.0),
            env(2, Some(true), 3.0),
            env(3, Some(false), 0.0),
            env(4, None, 0.0)
        ]))
        .unwrap();
        let s = map_stats(&envs);
        assert_eq!(s.environments, 4);
        assert_eq!(s.environments_online, 2);
        let t = s.totals.unwrap();
        assert_eq!(t[0], 10.0);
        assert_eq!(t[3], 14.0);
        assert_eq!(t[8], 2.0 * 1_073_741_824.0);

        let stats = stat_list(&s);
        assert_eq!(stats.len(), 12);
        assert_eq!(stats[0].label, "Running containers");
        assert_eq!(stats[0].value, "10");
        assert_eq!(stats[8].value, "2.0 GB");
        assert_eq!(stats[11].label, "Environments");
        assert_eq!(stats[11].value, "4");
    }

    #[test]
    fn no_totals_without_reachable_environments() {
        let envs: Vec<EnvironmentStats> =
            serde_json::from_value(json!([env(1, Some(false), 0.0)])).unwrap();
        let s = map_stats(&envs);
        assert_eq!(s.totals, None);
        let stats = stat_list(&s);
        assert_eq!(stats.len(), 2);
        assert_eq!(stats[0].label, "Environments online");
        assert_eq!(stats[0].value, "0");

        assert!(serde_json::from_value::<Vec<EnvironmentStats>>(json!([{ "id": 1 }])).is_err());
    }

    #[test]
    fn parses_timestamps_with_and_without_a_zone() {
        let want = "2026-01-01T12:00:00Z".parse::<DateTime<Utc>>().unwrap();
        assert_eq!(parse_timestamp("2026-01-01 12:00:00.000"), Some(want));
        assert_eq!(parse_timestamp("2026-01-01T12:00:00Z"), Some(want));
        assert_eq!(parse_timestamp("2026-01-01T14:00:00+02:00"), Some(want));
        assert_eq!(parse_timestamp("2026-01-01T14:00:00+0200"), Some(want));
        assert_eq!(parse_timestamp("garbage"), None);
    }

    #[test]
    fn maps_activity_to_notifications() {
        let activity: Activity = serde_json::from_value(json!({ "events": [
            { "id": 1, "environmentId": 1, "containerName": "web", "image": "nginx:latest", "action": "start", "timestamp": "2026-01-01 12:00:00.000" },
            { "id": 2, "environmentId": 9, "containerName": null, "image": "redis:7", "action": "pull", "timestamp": "2026-01-01T12:00:00Z" },
            { "id": 3, "action": "prune", "timestamp": "2026-01-01T12:00:00Z" }
        ] }))
        .unwrap();
        let envs = vec![Environment {
            id: 1,
            name: "Local".into(),
        }];
        let n = map_events("https://dockhand.example/activity", activity, &envs);
        assert_eq!(n[0].title, "web: start");
        assert_eq!(n[0].body, "nginx:latest · Local");
        assert_eq!(
            n[0].href.as_deref(),
            Some("https://dockhand.example/activity")
        );
        assert!(n[0].time.is_some());
        assert_eq!(n[1].title, "redis:7: pull");
        assert_eq!(n[1].body, "redis:7");
        assert_eq!(n[2].title, "—: prune");
        assert_eq!(n[2].body, "");
    }
}
