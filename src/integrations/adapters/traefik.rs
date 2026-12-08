//! Traefik: routers, services, middlewares and entry points from the API, for its widget.
//! Ported from Homarr's traefik/traefik-integration.ts and traefik-types.ts.
//!
//! Auth is optional: basic auth or a bearer token, as the dashboard's middleware requires.
//! Every endpoint is read on its own; the widget shows which ones failed, and the call
//! fails only when all of them do.

use reqwest::Method;
use serde_json::{Value, json};

use super::util::{opt_text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("traefik", |c| Box::pin(test(c)));
    r.extra
        .insert(("traefik", "dashboard"), |c, _| Box::pin(dashboard(c)));
    r.stats.insert("traefik", |c| Box::pin(stats(c)));
}

/// Detailed resources kept per instance; summary counts cover everything.
const MAX_RESOURCE_DETAILS: usize = 200;
/// Responses larger than this are refused, as in Homarr.
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

async fn get(c: &Ctx, path: &str) -> R<Value> {
    let res = send(c.authed(Method::GET, path)?).await?;
    let bytes = res.bytes().await?;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err(Error::Parse("Traefik response is too large".into()));
    }
    Ok(serde_json::from_slice(&bytes)?)
}

async fn version(c: &Ctx) -> R<Option<String>> {
    let v = get(c, "/api/version").await?;
    if !v.is_object() {
        return Err(Error::Parse("expected version information".into()));
    }
    Ok(opt_text(&v["Version"]))
}

async fn resources(c: &Ctx, path: &str) -> R<Vec<Value>> {
    match get(c, path).await? {
        Value::Array(a) => Ok(a),
        _ => Err(Error::Parse("expected a list".into())),
    }
}

async fn test(c: Ctx) -> R<()> {
    version(&c).await.map(|_| ())
}

const ENDPOINTS: [&str; 9] = [
    "entrypoints",
    "http/routers",
    "http/services",
    "http/middlewares",
    "tcp/routers",
    "tcp/services",
    "tcp/middlewares",
    "udp/routers",
    "udp/services",
];

/// `TraefikDashboardData`.
async fn dashboard(c: Ctx) -> R<Value> {
    let futs = ENDPOINTS.map(|e| {
        let c = c.clone();
        async move { resources(&c, &format!("/api/{e}")).await }
    });
    let (version, lists) = tokio::join!(version(&c), futures::future::join_all(futs));
    let version = match version {
        Err(e) if lists.iter().all(Result::is_err) => return Err(e),
        v => v,
    };
    let mut failed = Vec::new();
    if version.is_err() {
        failed.push("version");
    }
    let lists: Vec<Vec<Value>> = lists
        .into_iter()
        .zip(ENDPOINTS)
        .map(|(r, e)| {
            r.unwrap_or_else(|_| {
                failed.push(e);
                Vec::new()
            })
        })
        .collect();
    Ok(map_dashboard(version.ok().flatten(), &lists, &failed))
}

fn normalize_status(s: &Value) -> &'static str {
    match s.as_str().map(str::to_lowercase).as_deref() {
        Some("enabled") => "enabled",
        Some("disabled") => "disabled",
        Some("warning") => "warning",
        Some("error") => "error",
        _ => "unknown",
    }
}

fn summarize(list: &[Value]) -> Value {
    let count = |s: &str| {
        list.iter()
            .filter(|r| normalize_status(&r["status"]) == s)
            .count()
    };
    json!({ "total": list.len(), "enabled": count("enabled"), "warnings": count("warning"), "errors": count("error") })
}

/// `lists` follows `ENDPOINTS`.
fn map_dashboard(version: Option<String>, lists: &[Vec<Value>], failed: &[&str]) -> Value {
    let groups = [
        ("http", "router", &lists[1]),
        ("http", "service", &lists[2]),
        ("http", "middleware", &lists[3]),
        ("tcp", "router", &lists[4]),
        ("tcp", "service", &lists[5]),
        ("tcp", "middleware", &lists[6]),
        ("udp", "router", &lists[7]),
        ("udp", "service", &lists[8]),
    ];
    let mut details = Vec::new();
    for (protocol, kind, entries) in groups {
        let remaining = MAX_RESOURCE_DETAILS - details.len();
        if remaining == 0 {
            break;
        }
        details.extend(entries.iter().take(remaining).enumerate().map(|(i, r)| {
            json!({
                "protocol": protocol,
                "type": kind,
                "name": opt_text(&r["name"]).unwrap_or_else(|| format!("{kind}-{}", i + 1)),
                "provider": opt_text(&r["provider"]),
                "status": normalize_status(&r["status"]),
            })
        }));
    }
    let entry_points: Vec<String> = lists[0]
        .iter()
        .take(MAX_RESOURCE_DETAILS)
        .enumerate()
        .map(|(i, e)| opt_text(&e["name"]).unwrap_or_else(|| format!("entrypoint-{}", i + 1)))
        .collect();
    json!({
        "version": version,
        "entryPoints": entry_points,
        "resources": details,
        "failedEndpoints": failed,
        "http": { "routers": summarize(&lists[1]), "services": summarize(&lists[2]), "middlewares": summarize(&lists[3]) },
        "tcp": { "routers": summarize(&lists[4]), "services": summarize(&lists[5]), "middlewares": summarize(&lists[6]) },
        "udp": { "routers": summarize(&lists[7]), "services": summarize(&lists[8]) },
    })
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let d = dashboard(c).await?;
    let total = |kind: &str, protocols: &[&str]| {
        protocols
            .iter()
            .map(|p| d[*p][kind]["total"].as_f64().unwrap_or(0.0))
            .sum::<f64>()
    };
    Ok(vec![
        stat(
            "Routers",
            thousands(total("routers", &["http", "tcp", "udp"])),
        ),
        stat(
            "Services",
            thousands(total("services", &["http", "tcp", "udp"])),
        ),
        stat(
            "Middleware",
            thousands(total("middlewares", &["http", "tcp"])),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lists() -> Vec<Vec<Value>> {
        let mut l = vec![Vec::new(); 9];
        l[0] = vec![
            json!({ "name": "web", "address": ":80" }),
            json!({ "address": ":443" }),
        ];
        l[1] = vec![
            json!({ "name": "app@docker", "provider": "docker", "status": "enabled" }),
            json!({ "name": "bad@file", "provider": "file", "status": "Error" }),
            json!({ "status": "warning" }),
        ];
        l[3] = vec![json!({ "name": "auth@file", "status": "enabled" })];
        l
    }

    #[test]
    fn maps_resources_and_summaries() {
        let d = map_dashboard(Some("3.1.2".into()), &lists(), &["tcp/routers"]);
        assert_eq!(d["version"], "3.1.2");
        assert_eq!(d["entryPoints"], json!(["web", "entrypoint-2"]));
        assert_eq!(
            d["http"]["routers"],
            json!({ "total": 3, "enabled": 1, "warnings": 1, "errors": 1 })
        );
        assert_eq!(d["http"]["middlewares"]["total"], 1);
        assert_eq!(d["resources"][1]["status"], "error");
        assert_eq!(d["resources"][2]["name"], "router-3");
        assert_eq!(d["resources"][2]["provider"], Value::Null);
        assert_eq!(d["failedEndpoints"], json!(["tcp/routers"]));
    }

    #[test]
    fn caps_details_but_counts_everything() {
        let mut l = vec![Vec::new(); 9];
        l[1] = (0..250)
            .map(|i| json!({ "name": format!("router-{i}"), "status": "enabled" }))
            .collect();
        let d = map_dashboard(None, &l, &[]);
        assert_eq!(d["resources"].as_array().unwrap().len(), 200);
        assert_eq!(d["resources"][199]["name"], "router-199");
        assert_eq!(d["http"]["routers"]["total"], 250);
    }
}
