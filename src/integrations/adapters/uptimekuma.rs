//! Uptime Kuma: a public status page with its monitors, heartbeats, incidents and maintenance.
//! Ported from Homarr's uptime-kuma/ (integration, summary, types).
//!
//! Reads the public status page API: `/api/status-page/<slug>` for groups, monitors,
//! incidents and maintenance, and `/api/status-page/heartbeat/<slug>` for recent heartbeats
//! and 24-hour uptime. The slug comes from the widget option, else the integration's `slug`
//! secret, else "default". Status pages are public, so no credentials are sent.
//!
//! `extra` ("uptimeKuma", "statusPage") takes `{ statusPageSlug? }` and returns Homarr's
//! `UptimeKumaStatusPage` (times as Unix milliseconds).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("uptimeKuma", |c| Box::pin(test(c)));
    r.stats.insert("uptimeKuma", |c| Box::pin(stats(c)));
    r.notifications
        .insert("uptimeKuma", |c| Box::pin(notifications(c)));
    r.extra.insert(("uptimeKuma", "statusPage"), |c, args| {
        Box::pin(async move {
            let slug = args["statusPageSlug"].as_str().map(str::to_string);
            Ok(serde_json::to_value(
                status_page(&c, slug.as_deref()).await?,
            )?)
        })
    });
}

pub const MAX_HEARTBEATS: usize = 50;
const UPTIME_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;
const MINIMUM_STALE_AGE_MS: i64 = 10 * 60 * 1000;
const MISSED_CHECKS_UNTIL_STALE: i64 = 5;
const INCIDENT_STYLES: [&str; 6] = ["info", "warning", "danger", "primary", "light", "dark"];

// --- shapes (Homarr's UptimeKuma* types) -----------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Heartbeat {
    /// up, down, pending, maintenance, stale, unknown
    pub status: String,
    /// Unix ms
    pub time: i64,
    pub ping: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Tag {
    pub name: String,
    pub color: Option<String>,
    pub value: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub url: Option<String>,
    pub status: String,
    pub uptime24h: Option<f64>,
    pub ping: Option<f64>,
    pub last_check_at: Option<i64>,
    pub status_since: Option<i64>,
    pub certificate_days_remaining: Option<f64>,
    pub tags: Vec<Tag>,
    pub heartbeats: Vec<Heartbeat>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub monitors: Vec<Monitor>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Incident {
    pub id: i64,
    pub title: String,
    pub content: Option<String>,
    pub style: String,
    pub created_at: Option<i64>,
    pub updated_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Maintenance {
    pub id: i64,
    pub title: String,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StatusPage {
    pub title: String,
    pub url: String,
    pub groups: Vec<Group>,
    pub incidents: Vec<Incident>,
    pub maintenances: Vec<Maintenance>,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub up: u64,
    pub down: u64,
    pub pending: u64,
    pub maintenance: u64,
    pub stale: u64,
    pub unknown: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub total: u64,
    pub counts: Counts,
    pub average_uptime24h: Option<f64>,
    /// operational, degraded, outage, maintenance, unknown
    pub overall_status: &'static str,
}

// --- requests ----------------------------------------------------------------------------------

fn default_slug(c: &Ctx) -> String {
    match c.secret("slug") {
        Ok(s) => s.trim().to_lowercase(),
        Err(_) => "default".into(),
    }
}

/// Percent-encode a path segment (as `encodeURIComponent` does).
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

async fn fetch(c: &Ctx, slug: &str) -> R<(Value, Value)> {
    let slug = encode(slug);
    let page = c.json::<Value>(c.get(&format!("/api/status-page/{slug}")));
    let beats = c.json::<Value>(c.get(&format!("/api/status-page/heartbeat/{slug}")));
    let (page, beats) = futures::future::join(page, beats).await;
    Ok((page?, beats?))
}

async fn test(c: Ctx) -> R<()> {
    let slug = default_slug(&c);
    let page: Value = c
        .json(c.get(&format!("/api/status-page/{}", encode(&slug))))
        .await?;
    if !page["publicGroupList"].is_array() {
        return Err(Error::Parse("not an Uptime Kuma status page".into()));
    }
    let beats: Value = c
        .json(c.get(&format!("/api/status-page/heartbeat/{}", encode(&slug))))
        .await?;
    if !beats["heartbeatList"].is_object() || !beats["uptimeList"].is_object() {
        return Err(Error::Parse("not an Uptime Kuma heartbeat list".into()));
    }
    Ok(())
}

pub async fn status_page(c: &Ctx, slug: Option<&str>) -> R<StatusPage> {
    let slug = slug
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default_slug(c));
    let (page, beats) = fetch(c, &slug).await?;
    let url = c.external_url(&format!("/status/{}", encode(&slug)));
    map_status_page(
        &page,
        &beats,
        &slug,
        url,
        chrono::Utc::now().timestamp_millis(),
    )
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let page = status_page(&c, None).await?;
    let s = summarize(&unique_monitors(&page.groups));
    Ok(vec![
        stat("Monitors", thousands(s.total as f64)),
        stat("Up", s.counts.up),
        stat("Down", s.counts.down),
        stat("Pending", s.counts.pending),
        stat("Maintenance", s.counts.maintenance),
        stat("No recent data", s.counts.stale),
        stat(
            "Average uptime",
            s.average_uptime24h
                .map(|u| format!("{u:.2}%"))
                .unwrap_or_else(|| "–".into()),
        ),
    ])
}

async fn notifications(c: Ctx) -> R<Vec<Notification>> {
    Ok(to_notifications(&status_page(&c, None).await?))
}

// --- mapping -------------------------------------------------------------------------------------

/// Uptime Kuma sends "2026-10-17 09:00:00.000" in UTC without an offset.
pub fn parse_date(v: &Value) -> Option<i64> {
    let s = v.as_str().filter(|s| !s.is_empty())?;
    let normalized = if s.contains('T') {
        s.to_string()
    } else {
        s.replacen(' ', "T", 1)
    };
    if let Ok(d) = chrono::DateTime::parse_from_rfc3339(&normalized) {
        return Some(d.timestamp_millis());
    }
    chrono::NaiveDateTime::parse_from_str(&normalized, "%Y-%m-%dT%H:%M:%S%.f")
        .ok()
        .or_else(|| chrono::NaiveDateTime::parse_from_str(&normalized, "%Y-%m-%dT%H:%M").ok())
        .map(|n| n.and_utc().timestamp_millis())
}

fn status_from_code(code: i64) -> &'static str {
    match code {
        0 => "down",
        1 => "up",
        2 => "pending",
        3 => "maintenance",
        _ => "unknown",
    }
}

fn trimmed(v: &Value) -> Option<String> {
    v.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn int(v: &Value, what: &str) -> R<i64> {
    v.as_i64()
        .ok_or_else(|| Error::Parse(format!("{what} without a numeric id")))
}

pub fn map_status_page(
    page: &Value,
    beats: &Value,
    slug: &str,
    url: String,
    now: i64,
) -> R<StatusPage> {
    let groups_raw = page["publicGroupList"]
        .as_array()
        .ok_or_else(|| Error::Parse("no publicGroupList".into()))?;
    let list = beats["heartbeatList"]
        .as_object()
        .ok_or_else(|| Error::Parse("no heartbeatList".into()))?;
    let uptimes = beats["uptimeList"]
        .as_object()
        .ok_or_else(|| Error::Parse("no uptimeList".into()))?;

    let mut by_monitor: HashMap<i64, Vec<Heartbeat>> = HashMap::new();
    for (id, list) in list {
        let Ok(id) = id.parse::<i64>() else { continue };
        let mut hb: Vec<Heartbeat> = list
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| {
                Some(Heartbeat {
                    status: status_from_code(b["status"].as_i64().unwrap_or(-1)).into(),
                    time: parse_date(&b["time"])?,
                    ping: b["ping"].as_f64(),
                })
            })
            .collect();
        hb.sort_by_key(|b| b.time);
        let skip = hb.len().saturating_sub(MAX_HEARTBEATS);
        by_monitor.insert(id, hb.split_off(skip));
    }

    let mut groups = Vec::new();
    for g in groups_raw {
        let mut monitors = Vec::new();
        for m in g["monitorList"].as_array().into_iter().flatten() {
            let id = int(&m["id"], "monitor")?;
            let heartbeats = by_monitor.get(&id).cloned().unwrap_or_default();
            let uptime = uptimes.get(&format!("{id}_24")).and_then(Value::as_f64);
            monitors.push(map_monitor(m, id, heartbeats, uptime, now));
        }
        groups.push(Group {
            id: int(&g["id"], "group")?,
            name: g["name"].as_str().unwrap_or_default().into(),
            monitors,
        });
    }

    let mut incidents_raw: Vec<&Value> =
        page["incidents"].as_array().into_iter().flatten().collect();
    if page["incident"].is_object() {
        incidents_raw.push(&page["incident"]);
    }
    let mut incidents: Vec<Incident> = Vec::new();
    for i in incidents_raw {
        let inc = map_incident(i)?;
        // Later duplicates replace earlier ones in place, as a Map keyed by id would.
        match incidents.iter_mut().find(|x| x.id == inc.id) {
            Some(slot) => *slot = inc,
            None => incidents.push(inc),
        }
    }

    let maintenances = page["maintenanceList"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            Ok(Maintenance {
                id: int(&m["id"], "maintenance")?,
                title: trimmed(&m["title"]).unwrap_or_default(),
                description: trimmed(&m["description"]),
            })
        })
        .collect::<R<Vec<_>>>()?;

    Ok(StatusPage {
        title: trimmed(&page["config"]["title"]).unwrap_or_else(|| slug.to_string()),
        url,
        groups,
        incidents,
        maintenances,
    })
}

fn map_monitor(
    m: &Value,
    id: i64,
    heartbeats: Vec<Heartbeat>,
    uptime: Option<f64>,
    now: i64,
) -> Monitor {
    let latest = heartbeats.last();
    let within_window = latest.is_some_and(|l| now - l.time <= UPTIME_WINDOW_MS);
    let status = monitor_status(latest, check_interval(&heartbeats), now);
    let status_since = if status == "stale" {
        None
    } else {
        status_since(&heartbeats)
    };
    let cert = if m["validCert"] == true {
        m["certExpiryDaysRemaining"].as_f64()
    } else {
        None
    };
    Monitor {
        id,
        name: m["name"].as_str().unwrap_or_default().into(),
        kind: m["type"].as_str().map(str::to_string),
        url: trimmed(&m["url"]),
        status: status.into(),
        uptime24h: uptime
            .filter(|_| within_window)
            .map(|u| (u * 100.0).clamp(0.0, 100.0)),
        ping: latest.and_then(|l| l.ping),
        last_check_at: latest.map(|l| l.time),
        status_since,
        certificate_days_remaining: cert,
        tags: m["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| Tag {
                name: t["name"].as_str().unwrap_or_default().into(),
                color: t["color"].as_str().map(str::to_string),
                value: trimmed(&t["value"]),
            })
            .collect(),
        heartbeats,
    }
}

fn monitor_status(latest: Option<&Heartbeat>, interval: Option<i64>, now: i64) -> &'static str {
    let Some(latest) = latest else {
        return "unknown";
    };
    let stale_after = match interval {
        None => UPTIME_WINDOW_MS,
        Some(i) => MINIMUM_STALE_AGE_MS.max(i * MISSED_CHECKS_UNTIL_STALE),
    };
    if now - latest.time > stale_after {
        return "stale";
    }
    match latest.status.as_str() {
        "up" => "up",
        "down" => "down",
        "pending" => "pending",
        "maintenance" => "maintenance",
        _ => "unknown",
    }
}

/// The median gap between heartbeats (upper median, as Homarr picks it).
fn check_interval(hb: &[Heartbeat]) -> Option<i64> {
    let mut gaps: Vec<i64> = hb.windows(2).map(|w| w[1].time - w[0].time).collect();
    if gaps.is_empty() {
        return None;
    }
    gaps.sort_unstable();
    Some(gaps[gaps.len() / 2])
}

fn status_since(hb: &[Heartbeat]) -> Option<i64> {
    let latest = hb.last()?;
    (0..hb.len().saturating_sub(1))
        .rev()
        .find(|&i| hb[i].status != latest.status)
        .map(|i| hb[i + 1].time)
}

fn map_incident(i: &Value) -> R<Incident> {
    let style = i["style"]
        .as_str()
        .filter(|s| INCIDENT_STYLES.contains(s))
        .unwrap_or("warning");
    Ok(Incident {
        id: int(&i["id"], "incident")?,
        title: trimmed(&i["title"]).unwrap_or_default(),
        content: trimmed(&i["content"]),
        style: style.into(),
        created_at: parse_date(&i["createdDate"]),
        updated_at: parse_date(&i["lastUpdatedDate"]),
    })
}

// --- summary -------------------------------------------------------------------------------------

/// Each monitor once, even when it sits in several groups (the last copy wins, in first order).
pub fn unique_monitors(groups: &[Group]) -> Vec<Monitor> {
    let mut out: Vec<Monitor> = Vec::new();
    for m in groups.iter().flat_map(|g| &g.monitors) {
        match out.iter_mut().find(|x| x.id == m.id) {
            Some(slot) => *slot = m.clone(),
            None => out.push(m.clone()),
        }
    }
    out
}

fn inactive(status: &str) -> bool {
    status == "stale" || status == "unknown"
}

pub fn summarize(monitors: &[Monitor]) -> Summary {
    let mut counts = Counts::default();
    for m in monitors {
        match m.status.as_str() {
            "up" => counts.up += 1,
            "down" => counts.down += 1,
            "pending" => counts.pending += 1,
            "maintenance" => counts.maintenance += 1,
            "stale" => counts.stale += 1,
            _ => counts.unknown += 1,
        }
    }
    let active: Vec<&Monitor> = monitors.iter().filter(|m| !inactive(&m.status)).collect();
    let uptimes: Vec<f64> = active.iter().filter_map(|m| m.uptime24h).collect();
    let average = if uptimes.is_empty() {
        None
    } else {
        Some(uptimes.iter().sum::<f64>() / uptimes.len() as f64)
    };
    let n = active.len() as u64;
    let overall = if n == 0 {
        "unknown"
    } else if counts.down == n {
        "outage"
    } else if counts.down + counts.pending > 0 {
        "degraded"
    } else if counts.maintenance > 0 {
        "maintenance"
    } else if counts.stale + counts.unknown > 0 {
        "unknown"
    } else {
        "operational"
    };
    Summary {
        total: monitors.len() as u64,
        counts,
        average_uptime24h: average,
        overall_status: overall,
    }
}

// --- notifications -------------------------------------------------------------------------------

pub fn to_notifications(page: &StatusPage) -> Vec<Notification> {
    let ms = |t: i64| chrono::DateTime::from_timestamp_millis(t);
    let mut out: Vec<Notification> = page
        .incidents
        .iter()
        .filter_map(|i| {
            let time = i.updated_at.or(i.created_at)?;
            Some(Notification {
                id: format!("incident-{}", i.id),
                revision: None,
                time: ms(time),
                title: if i.title.is_empty() {
                    page.title.clone()
                } else {
                    i.title.clone()
                },
                body: i.content.clone().unwrap_or_default(),
                href: Some(page.url.clone()),
            })
        })
        .collect();
    for m in unique_monitors(&page.groups) {
        if m.status != "down" && m.status != "pending" {
            continue;
        }
        let Some(time) = m.status_since.or(m.heartbeats.first().map(|h| h.time)) else {
            continue;
        };
        let body = if m.status == "pending" {
            "The service is pending confirmation of an outage."
        } else {
            "The service is down."
        };
        out.push(Notification {
            id: format!("monitor-{}-{}", m.id, m.status),
            // The same monitor going down again keeps its ID; when it went down tells the
            // outages apart, so the notifications widget can chime for each one.
            revision: m.status_since.map(|t| t.to_string()),
            time: ms(time),
            title: m.name.clone(),
            body: body.into(),
            href: Some(page.url.clone()),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        use chrono::TimeZone;
        chrono::Utc
            .with_ymd_and_hms(y, mo, d, h, mi, 0)
            .unwrap()
            .timestamp_millis()
    }

    fn beat(status: i64, time: &str, ping: Option<f64>) -> Value {
        json!({ "status": status, "time": time, "msg": "", "ping": ping })
    }

    #[test]
    fn maps_an_uptime_kuma_2_status_page() {
        let page = json!({
            "config": { "slug": "homelab", "title": "Homelab" },
            "incidents": [{ "id": 4, "style": "danger", "title": "NAS outage", "content": "Disk replacement in progress",
                "pin": true, "active": true, "createdDate": "2026-10-17 08:00:00", "lastUpdatedDate": null }],
            "maintenanceList": [{ "id": 2, "title": "Router firmware", "description": "", "strategy": "manual" }],
            "publicGroupList": [{ "id": 1, "name": "Core", "weight": 1, "monitorList": [
                { "id": 10, "name": "Docs", "sendUrl": 1, "type": "http", "url": "https://docs.example.com",
                  "tags": [{ "id": 1, "monitor_id": 10, "tag_id": 3, "value": "", "name": "web", "color": "#2563eb" }],
                  "certExpiryDaysRemaining": 41, "validCert": true },
                { "id": 20, "name": "NAS", "sendUrl": 0, "type": "ping", "certExpiryDaysRemaining": "", "validCert": false }
            ]}]
        });
        let beats = json!({
            "heartbeatList": {
                "10": [beat(1, "2026-10-17 09:00:00.000", Some(120.0)), beat(1, "2026-10-17 09:01:00.000", Some(80.0))],
                "20": [beat(1, "2026-10-17 09:00:00.000", Some(2.0)), beat(0, "2026-10-17 09:01:00.000", None), beat(0, "2026-10-17 09:02:00.000", None)]
            },
            "uptimeList": { "10_24": 1, "20_24": 0.875 }
        });
        let now = ms(2026, 10, 17, 9, 5);
        let p = map_status_page(
            &page,
            &beats,
            "homelab",
            "https://status.example.com/status/homelab".into(),
            now,
        )
        .unwrap();
        assert_eq!(p.title, "Homelab");
        assert_eq!(
            p.incidents,
            vec![Incident {
                id: 4,
                title: "NAS outage".into(),
                content: Some("Disk replacement in progress".into()),
                style: "danger".into(),
                created_at: Some(ms(2026, 10, 17, 8, 0)),
                updated_at: None,
            }]
        );
        assert_eq!(
            p.maintenances,
            vec![Maintenance {
                id: 2,
                title: "Router firmware".into(),
                description: None
            }]
        );
        let docs = &p.groups[0].monitors[0];
        assert_eq!(docs.status, "up");
        assert_eq!(docs.uptime24h, Some(100.0));
        assert_eq!(docs.ping, Some(80.0));
        assert_eq!(docs.last_check_at, Some(ms(2026, 10, 17, 9, 1)));
        assert_eq!(docs.status_since, None);
        assert_eq!(docs.certificate_days_remaining, Some(41.0));
        assert_eq!(
            docs.tags,
            vec![Tag {
                name: "web".into(),
                color: Some("#2563eb".into()),
                value: None
            }]
        );
        let nas = &p.groups[0].monitors[1];
        assert_eq!(nas.status, "down");
        assert_eq!(nas.uptime24h, Some(87.5));
        assert_eq!(nas.ping, None);
        assert_eq!(nas.url, None);
        assert_eq!(nas.status_since, Some(ms(2026, 10, 17, 9, 1)));
        assert_eq!(nas.certificate_days_remaining, None);
        assert_eq!(nas.heartbeats.len(), 3);

        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["groups"][0]["monitors"][0]["type"], "http");
        assert!(v["groups"][0]["monitors"][0]["certificateDaysRemaining"].is_number());

        let s = summarize(&unique_monitors(&p.groups));
        assert_eq!((s.total, s.counts.up, s.counts.down), (2, 1, 1));
        assert_eq!(s.overall_status, "degraded");
        assert_eq!(s.average_uptime24h, Some(93.75));

        let n = to_notifications(&p);
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].id, "incident-4");
        assert_eq!(n[0].revision, None);
        assert_eq!(n[1].id, "monitor-20-down");
        // When the monitor went down, as Homarr's `statusSince.toString()`.
        assert_eq!(n[1].revision, Some(ms(2026, 10, 17, 9, 1).to_string()));
        assert_eq!(n[1].revision.as_deref(), Some("1792227660000"));
    }

    #[test]
    fn monitor_notifications_without_a_status_change_have_no_revision() {
        let page = json!({ "publicGroupList": [{ "id": 1, "name": "G", "monitorList": [
            { "id": 3, "name": "Single" }
        ]}]});
        let beats = json!({
            "heartbeatList": { "3": [beat(0, "2026-10-17 09:00:00", None)] },
            "uptimeList": {}
        });
        let p = map_status_page(
            &page,
            &beats,
            "default",
            String::new(),
            ms(2026, 10, 17, 9, 1),
        )
        .unwrap();
        let n = to_notifications(&p);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].id, "monitor-3-down");
        assert_eq!(
            n[0].time.map(|t| t.timestamp_millis()),
            Some(ms(2026, 10, 17, 9, 0))
        );
        assert_eq!(n[0].revision, None);
        // A revision is listed only when there is one.
        assert!(
            serde_json::to_value(&n[0])
                .unwrap()
                .get("revision")
                .is_none()
        );
    }

    #[test]
    fn supports_uptime_kuma_1_and_stale_monitors() {
        let page = json!({
            "config": { "slug": "default", "title": "" },
            "incident": { "id": 1, "style": "info", "title": "Planned work", "content": null, "createdDate": "2024-01-01 10:00:00" },
            "maintenanceList": [],
            "publicGroupList": [{ "id": 1, "name": "Services", "monitorList": [
                { "id": 1, "name": "Pending", "type": "http" },
                { "id": 2, "name": "Maintenance", "type": "http" },
                { "id": 3, "name": "Never checked", "type": "http" },
                { "id": 4, "name": "Last checked last week", "type": "http" }
            ]}]
        });
        let beats = json!({
            "heartbeatList": {
                "1": [beat(2, "2024-01-01 10:00:00", None)],
                "2": [beat(3, "2024-01-01 10:00:00", None)],
                "4": [beat(1, "2023-12-24 10:00:00", None)]
            },
            "uptimeList": { "1_24": 0.5, "3_24": 0, "4_24": 0 }
        });
        let p = map_status_page(
            &page,
            &beats,
            "default",
            String::new(),
            ms(2024, 1, 1, 12, 0),
        )
        .unwrap();
        assert_eq!(p.title, "default");
        assert_eq!(p.incidents[0].style, "info");
        assert_eq!(p.incidents[0].created_at, Some(ms(2024, 1, 1, 10, 0)));
        let got: Vec<_> = p.groups[0]
            .monitors
            .iter()
            .map(|m| (m.status.as_str(), m.uptime24h))
            .collect();
        assert_eq!(
            got,
            vec![
                ("pending", Some(50.0)),
                ("maintenance", None),
                ("unknown", None),
                ("stale", None)
            ]
        );
    }

    #[test]
    fn marks_old_heartbeats_stale_and_keeps_50_newest() {
        let every_minute = |h: u32, m: u32| -> Value {
            (0..5)
                .map(|i| {
                    let t = chrono::DateTime::from_timestamp_millis(
                        ms(2026, 10, 17, h, m) - (4 - i) * 60_000,
                    )
                    .unwrap();
                    beat(1, &t.to_rfc3339(), None)
                })
                .collect()
        };
        let page = json!({ "publicGroupList": [{ "id": 1, "name": "Group", "monitorList": [
            { "id": 1, "name": "Active" }, { "id": 2, "name": "Stopped" }, { "id": 3, "name": "Single" },
            { "id": 4, "name": "Two-hourly" }, { "id": 5, "name": "Old" }
        ]}]});
        let beats = json!({
            "heartbeatList": {
                "1": every_minute(9, 4), "2": every_minute(8, 30),
                "3": [beat(0, "2026-10-17 08:00:00", None)],
                "4": [beat(1, "2026-10-17 06:00:00", None), beat(1, "2026-10-17 08:00:00", None)],
                "5": [beat(1, "2026-10-15 09:00:00", None)]
            },
            "uptimeList": { "1_24": 1, "2_24": 0.99, "3_24": 0, "4_24": 1, "5_24": 1 }
        });
        let p = map_status_page(
            &page,
            &beats,
            "default",
            String::new(),
            ms(2026, 10, 17, 9, 5),
        )
        .unwrap();
        let got: Vec<_> = p.groups[0]
            .monitors
            .iter()
            .map(|m| (m.status.as_str(), m.uptime24h))
            .collect();
        assert_eq!(
            got,
            vec![
                ("up", Some(100.0)),
                ("stale", Some(99.0)),
                ("down", Some(0.0)),
                ("up", Some(100.0)),
                ("stale", None)
            ]
        );

        let many: Vec<Value> = (0..100)
            .rev()
            .map(|i| {
                beat(
                    1,
                    &chrono::DateTime::from_timestamp_millis(ms(2026, 1, 1, 0, 0) + i * 60_000)
                        .unwrap()
                        .to_rfc3339(),
                    Some(i as f64),
                )
            })
            .collect();
        let page = json!({ "publicGroupList": [{ "id": 1, "name": "G", "monitorList": [{ "id": 7, "name": "Busy" }] }] });
        let beats = json!({ "heartbeatList": { "7": many }, "uptimeList": {} });
        let p = map_status_page(
            &page,
            &beats,
            "default",
            String::new(),
            ms(2026, 1, 1, 2, 0),
        )
        .unwrap();
        let hb = &p.groups[0].monitors[0].heartbeats;
        assert_eq!(hb.len(), 50);
        assert_eq!(hb[0].time, ms(2026, 1, 1, 0, 50));
        assert_eq!(hb[49].time, ms(2026, 1, 1, 1, 39));
    }

    #[test]
    fn encodes_slugs() {
        assert_eq!(encode("home lab/x"), "home%20lab%2Fx");
        assert_eq!(encode("homelab"), "homelab");
    }
}
