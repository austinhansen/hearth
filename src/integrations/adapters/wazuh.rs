//! Wazuh: agents from the server API, alerts, vulnerabilities, file integrity and failed
//! logins from the indexer. Ported from Homarr's wazuh/ (integration, queries, types, errors).
//!
//! Credentials come in three shapes:
//! - username + password: the address is the Wazuh server API (port 55000), which issues a
//!   JWT from `POST /security/user/authenticate?raw=true` with basic auth;
//! - the same plus an indexer address, username and password for alerts;
//! - indexer username + password only: the address is the indexer (port 9200).
//!
//! The server API has no alert search, so everything except agents and the manager version
//! needs the indexer (OpenSearch `_search` with basic auth).
//!
//! `extra` capabilities, all returning camelCase JSON shaped like Homarr's types:
//! `("wazuh", "agents")`, `"alerts"` `{minLevel, limit, hours}`, `"summary"` `{range}`,
//! `"timeline"` `{range, interval, minLevel}`, `"topList"` `{kind, range, limit, minLevel}`,
//! `"vulnerabilities"` `{cveLimit, agentLimit, cveOrder, minSeverity}`,
//! `"fim"` `{range, event, limit, includeRegistry}`, `"authFailures"` `{hours, limit}`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::util::{num, opt_text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert("wazuh", AdapterAuth::Dynamic(http_auth));
    r.test.insert("wazuh", |c| Box::pin(test(c)));
    r.stats.insert("wazuh", |c| Box::pin(stats(c)));
    r.notifications
        .insert("wazuh", |c| Box::pin(notifications(c)));
    r.extra
        .insert(("wazuh", "agents"), |c, _| Box::pin(agents_overview(c)));
    r.extra
        .insert(("wazuh", "alerts"), |c, a| Box::pin(alerts_extra(c, a)));
    r.extra
        .insert(("wazuh", "summary"), |c, a| Box::pin(summary_extra(c, a)));
    r.extra
        .insert(("wazuh", "timeline"), |c, a| Box::pin(timeline(c, a)));
    r.extra
        .insert(("wazuh", "topList"), |c, a| Box::pin(top_list(c, a)));
    r.extra.insert(("wazuh", "vulnerabilities"), |c, a| {
        Box::pin(vulnerabilities(c, a))
    });
    r.extra.insert(("wazuh", "fim"), |c, a| Box::pin(fim(c, a)));
    r.extra.insert(("wazuh", "authFailures"), |c, a| {
        Box::pin(auth_failures(c, a))
    });
}

const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// The Wazuh API issues 900 second tokens by default; refresh well before that.
const TOKEN_TTL: Duration = Duration::from_secs(600);
/// Agent snapshots in wazuh-monitoring-* are written as one batch spanning a few milliseconds.
const MONITORING_SNAPSHOT_WINDOW_MS: i64 = 5 * 60 * 1000;
/// Upper bound for agent lists; larger fleets should use the Wazuh dashboard.
const MAX_AGENTS: usize = 1000;
/// Wazuh's default email_alert_level: notifications list what Wazuh would send as email.
const NOTIFICATION_MIN_LEVEL: u32 = 12;
const NOTIFICATION_WINDOW_HOURS: u32 = 24;
const NOTIFICATION_LIMIT: u32 = 25;
const MAX_TIMELINE_BUCKETS: i64 = 400;

// --- errors ----------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Api,
    Indexer,
}

impl Target {
    fn name(self) -> &'static str {
        match self {
            Target::Api => "The Wazuh server API",
            Target::Indexer => "The Wazuh indexer",
        }
    }
}

fn indexer_required() -> Error {
    Error::Other(
        "Alerts, vulnerabilities and file integrity events come from the Wazuh indexer. Add an indexer address, username and password to the integration.".into(),
    )
}

/// Say which half of Wazuh failed, in the words Homarr's widget uses.
fn target_error(t: Target, e: Error) -> Error {
    let who = t.name();
    let whom = who.replacen("The", "the", 1);
    Error::Other(match e {
        Error::Unauthorized => format!(
            "{who} rejected the credentials. Check the username and password; the server API (port 55000) and the indexer (port 9200) use separate users."
        ),
        Error::Connect => format!(
            "Can't reach {whom}. Check the address, port and firewall; a default all-in-one install only lets the indexer listen on localhost."
        ),
        Error::Timeout => format!(
            "{who} didn't answer within 15 seconds. It may be overloaded, or the address may be wrong."
        ),
        Error::Tls => {
            format!("The secure connection to {whom} failed. Check its address and certificate.")
        }
        Error::Status(s) => format!("{who} answered with an error ({s})."),
        Error::NotFound => format!(
            "{who} answered 404. Check that the address points to the server API or indexer, not the dashboard."
        ),
        Error::Parse(_) => format!(
            "{who} sent something unexpected. Check that the address points to the server API or indexer, not the dashboard."
        ),
        other => return other,
    })
}

// --- endpoints and requests ----------------------------------------------------------------------

struct Endpoint {
    url: String,
    user: String,
    pass: String,
}

struct Endpoints {
    api: Option<Endpoint>,
    indexer: Option<Endpoint>,
}

fn endpoints(c: &Context) -> Endpoints {
    let s = |k: &str| c.secret(k).unwrap_or("").to_string();
    let has_api = c.has_secret("username") && c.has_secret("password");
    let has_indexer = c.has_secret("wazuhIndexerUsername") && c.has_secret("wazuhIndexerPassword");
    let api = has_api.then(|| Endpoint {
        url: c.integ.url.trim_end_matches('/').to_string(),
        user: s("username"),
        pass: s("password"),
    });
    let indexer_url = if !has_indexer {
        None
    } else if c.has_secret("wazuhIndexerUrl") {
        Some(s("wazuhIndexerUrl"))
    } else if !has_api {
        Some(c.integ.url.clone())
    } else {
        None
    };
    let indexer = indexer_url.map(|u| Endpoint {
        url: u.trim_end_matches('/').to_string(),
        user: s("wazuhIndexerUsername"),
        pass: s("wazuhIndexerPassword"),
    });
    Endpoints { api, indexer }
}

/// JWTs by integration id.
static TOKENS: LazyLock<Mutex<HashMap<String, (String, Instant)>>> =
    LazyLock::new(Default::default);

async fn send(t: Target, req: reqwest::RequestBuilder) -> R<reqwest::Response> {
    let res = req
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|e| target_error(t, e.into()))?;
    if !res.status().is_success() {
        return Err(target_error(t, Error::from_status(res.status())));
    }
    Ok(res)
}

async fn authenticate(c: &Context, api: &Endpoint) -> R<String> {
    let req = c
        .client
        .post(format!("{}/security/user/authenticate?raw=true", api.url))
        .basic_auth(&api.user, Some(&api.pass));
    let res = send(Target::Api, req).await?;
    let token = res
        .text()
        .await
        .map_err(|e| target_error(Target::Api, e.into()))?
        .trim()
        .to_string();
    if token.is_empty() || token.starts_with('{') {
        return Err(target_error(Target::Api, Error::Parse("no token".into())));
    }
    Ok(token)
}

async fn api_token(c: &Context, api: &Endpoint) -> R<String> {
    if let Some((t, at)) = TOKENS.lock().unwrap().get(&c.integ.id)
        && at.elapsed() < TOKEN_TTL
    {
        return Ok(t.clone());
    }
    let t = authenticate(c, api).await?;
    TOKENS
        .lock()
        .unwrap()
        .insert(c.integ.id.clone(), (t.clone(), Instant::now()));
    Ok(t)
}

/// GET from the server API, returning its `data`. Retries once with a new token on 401.
async fn api_get(c: &Context, path: &str, query: &[(&str, String)]) -> R<Value> {
    let eps = endpoints(c);
    let api = eps
        .api
        .as_ref()
        .ok_or_else(|| target_error(Target::Api, Error::Unauthorized))?;
    let build = |token: &str| {
        c.client
            .get(format!("{}{path}", api.url))
            .query(query)
            .bearer_auth(token)
            .timeout(REQUEST_TIMEOUT)
    };
    let mut res = build(&api_token(c, api).await?)
        .send()
        .await
        .map_err(|e| target_error(Target::Api, e.into()))?;
    if res.status() == StatusCode::UNAUTHORIZED {
        TOKENS.lock().unwrap().remove(&c.integ.id);
        res = build(&api_token(c, api).await?)
            .send()
            .await
            .map_err(|e| target_error(Target::Api, e.into()))?;
    }
    if !res.status().is_success() {
        return Err(target_error(Target::Api, Error::from_status(res.status())));
    }
    let body: Value = res
        .json()
        .await
        .map_err(|e| target_error(Target::Api, e.into()))?;
    match body.get("data") {
        Some(d) => Ok(d.clone()),
        None => Err(target_error(Target::Api, Error::Parse("no data".into()))),
    }
}

async fn indexer_search(c: &Context, index: &str, query: Value) -> R<Value> {
    let eps = endpoints(c);
    let ix = eps.indexer.as_ref().ok_or_else(indexer_required)?;
    let req = c
        .client
        .request(
            Method::POST,
            format!(
                "{}/{index}/_search?ignore_unavailable=true&allow_no_indices=true",
                ix.url
            ),
        )
        .basic_auth(&ix.user, Some(&ix.pass))
        .json(&query);
    let res = send(Target::Indexer, req).await?;
    res.json()
        .await
        .map_err(|e| target_error(Target::Indexer, e.into()))
}

async fn indexer_get(c: &Context, path: &str) -> R<Value> {
    let eps = endpoints(c);
    let ix = eps.indexer.as_ref().ok_or_else(indexer_required)?;
    let req = c
        .client
        .get(format!("{}{path}", ix.url))
        .basic_auth(&ix.user, Some(&ix.pass));
    let res = send(Target::Indexer, req).await?;
    res.json()
        .await
        .map_err(|e| target_error(Target::Indexer, e.into()))
}

// --- shared mapping ------------------------------------------------------------------------------

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn iso(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn range_ms(range: &str) -> i64 {
    let h = 60 * 60 * 1000;
    match range {
        "1h" => h,
        "7d" => 7 * 24 * h,
        "30d" => 30 * 24 * h,
        _ => 24 * h,
    }
}

/// A known range, or "24h".
fn norm_range(v: &Value) -> &'static str {
    match v.as_str() {
        Some("1h") => "1h",
        Some("7d") => "7d",
        Some("30d") => "30d",
        _ => "24h",
    }
}

const INTERVALS: [(&str, i64); 9] = [
    ("1m", 60_000),
    ("5m", 5 * 60_000),
    ("15m", 15 * 60_000),
    ("30m", 30 * 60_000),
    ("1h", 3_600_000),
    ("3h", 3 * 3_600_000),
    ("6h", 6 * 3_600_000),
    ("12h", 12 * 3_600_000),
    ("1d", 24 * 3_600_000),
];

fn resolve_interval_ms(range: &str, interval: &str) -> i64 {
    let auto = match range {
        "1h" => "1m",
        "7d" => "3h",
        "30d" => "12h",
        _ => "30m",
    };
    let pick = if interval == "auto" { auto } else { interval };
    let requested = INTERVALS
        .iter()
        .find(|(k, _)| *k == pick)
        .map(|(_, v)| *v)
        .unwrap_or(30 * 60_000);
    let minimum = (range_ms(range) + MAX_TIMELINE_BUCKETS - 1) / MAX_TIMELINE_BUCKETS;
    if requested >= minimum {
        return requested;
    }
    INTERVALS
        .iter()
        .map(|(_, v)| *v)
        .find(|v| *v >= minimum)
        .unwrap_or(24 * 3_600_000)
}

/// Rule level buckets used by the Wazuh dashboard.
fn severity_agg() -> Value {
    json!({ "range": { "field": "rule.level", "keyed": false, "ranges": [
        { "key": "low", "to": 7 },
        { "key": "medium", "from": 7, "to": 12 },
        { "key": "high", "from": 12, "to": 15 },
        { "key": "critical", "from": 15 },
    ] } })
}

fn severity_counts(result: &Value, total: f64) -> Value {
    let count = |k: &str| {
        result["buckets"]
            .as_array()
            .and_then(|b| b.iter().find(|x| x["key"] == k))
            .map(|x| num(&x["doc_count"]))
            .unwrap_or(0.0)
    };
    json!({ "total": total, "low": count("low"), "medium": count("medium"), "high": count("high"), "critical": count("critical") })
}

fn total_hits(v: &Value) -> f64 {
    if v.is_number() {
        num(v)
    } else {
        num(&v["value"])
    }
}

fn buckets(v: &Value) -> &[Value] {
    v["buckets"].as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn as_list(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(a) => a.iter().filter(|x| x.is_string()).cloned().collect(),
        Value::String(_) => vec![v.clone()],
        _ => vec![],
    }
}

fn agent_status(v: &Value) -> &'static str {
    match v.as_str() {
        Some("active") => "active",
        Some("disconnected") => "disconnected",
        Some("never_connected") => "never_connected",
        Some("pending") => "pending",
        _ => "unknown",
    }
}

fn agent_version(v: &Value) -> Value {
    match v.as_str() {
        Some(s) => {
            let t = s.trim_start();
            let t = if t.len() >= 6
                && t[..5].eq_ignore_ascii_case("wazuh")
                && t[5..].starts_with(char::is_whitespace)
            {
                t[5..].trim_start()
            } else {
                s
            };
            json!(t)
        }
        None => Value::Null,
    }
}

fn str_or_null(v: &Value) -> Value {
    v.as_str().map(|s| json!(s)).unwrap_or(Value::Null)
}

/// One agent from the API (`/agents`) or a monitoring snapshot.
fn map_agent(a: &Value) -> Value {
    let id = a["id"].as_str().unwrap_or_default();
    json!({
        "id": id,
        "name": a["name"].as_str().unwrap_or(id),
        "status": agent_status(&a["status"]),
        "ip": str_or_null(&a["ip"]),
        "osName": str_or_null(&a["os"]["name"]),
        "osVersion": str_or_null(&a["os"]["version"]),
        "osPlatform": a["os"]["platform"].as_str().map(|s| json!(s.to_lowercase())).unwrap_or(Value::Null),
        "version": agent_version(&a["version"]),
        "lastKeepAlive": str_or_null(&a["lastKeepAlive"]),
        "groups": as_list(&a["group"]),
    })
}

fn map_agents_from_api(summary: &Value, agents: &Value) -> Value {
    let c = &summary["connection"];
    let list: Vec<Value> = agents["affected_items"]
        .as_array()
        .into_iter()
        .flatten()
        // Agent 000 is the manager itself; the Wazuh dashboard hides it as well.
        .filter(|a| a["id"] != "000")
        .map(map_agent)
        .collect();
    json!({
        "source": "api",
        "asOf": iso(now_ms()),
        "counts": {
            "active": num(&c["active"]),
            "disconnected": num(&c["disconnected"]),
            "neverConnected": num(&c["never_connected"]),
            "pending": num(&c["pending"]),
            "total": num(&c["total"]),
        },
        "agents": list,
    })
}

fn map_agents_from_snapshot(hits: &Value, latest_ms: i64) -> Value {
    let mut seen = std::collections::HashSet::new();
    let mut agents = Vec::new();
    for hit in hits["hits"]["hits"].as_array().into_iter().flatten() {
        let src = &hit["_source"];
        let Some(id) = src["id"]
            .as_str()
            .filter(|id| !id.is_empty() && *id != "000")
        else {
            continue;
        };
        if seen.insert(id.to_string()) {
            agents.push(map_agent(src));
        }
    }
    let (mut active, mut disconnected, mut never, mut pending) = (0, 0, 0, 0);
    for a in &agents {
        match a["status"].as_str() {
            Some("active") => active += 1,
            Some("disconnected") => disconnected += 1,
            Some("never_connected") => never += 1,
            Some("pending") => pending += 1,
            _ => {}
        }
    }
    agents.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .cmp(&b["name"].as_str().unwrap_or("").to_lowercase())
    });
    json!({
        "source": "indexer",
        "asOf": iso(latest_ms),
        "counts": { "total": agents.len(), "active": active, "disconnected": disconnected, "neverConnected": never, "pending": pending },
        "agents": agents,
    })
}

const ALERT_SOURCE_FIELDS: [&str; 12] = [
    "id",
    "timestamp",
    "rule.id",
    "rule.level",
    "rule.description",
    "rule.groups",
    "rule.mitre.id",
    "rule.mitre.tactic",
    "rule.mitre.technique",
    "agent.id",
    "agent.name",
    "data.srcip",
];

fn map_alert(hit: &Value) -> Value {
    let s = &hit["_source"];
    json!({
        "id": hit["_id"].as_str().unwrap_or_default(),
        "alertId": str_or_null(&s["id"]),
        "timestamp": s["timestamp"].as_str().map(str::to_string).unwrap_or_else(|| iso(0)),
        "level": num(&s["rule"]["level"]),
        "ruleId": str_or_null(&s["rule"]["id"]),
        "description": s["rule"]["description"].as_str().unwrap_or_default(),
        "agentId": str_or_null(&s["agent"]["id"]),
        "agentName": str_or_null(&s["agent"]["name"]),
        "sourceIp": str_or_null(&s["data"]["srcip"]),
        "groups": as_list(&s["rule"]["groups"]),
        "mitre": {
            "ids": as_list(&s["rule"]["mitre"]["id"]),
            "tactics": as_list(&s["rule"]["mitre"]["tactic"]),
            "techniques": as_list(&s["rule"]["mitre"]["technique"]),
        },
    })
}

fn kuery(q: &str) -> String {
    let inner = format!(
        "(filters:!(),query:(language:kuery,query:'{}'))",
        q.replace('!', "!!").replace('\'', "!'")
    );
    encode(&inner)
}

/// encodeURIComponent.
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

/// Link to an alert in the Wazuh dashboard (4.9+ routes): events filtered by the alert id,
/// within five minutes of it.
fn alert_dashboard_url(dashboard: &str, alert: &Value) -> String {
    let t = alert["timestamp"]
        .as_str()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp_millis())
        .unwrap_or(0);
    let w = 5 * 60 * 1000;
    let mut url = format!(
        "{}/app/threat-hunting#/overview/?tab=general&tabView=events",
        dashboard.trim_end_matches('/')
    );
    if let Some(a) = alert["agentId"].as_str() {
        url += &format!("&agentId={}", encode(a));
    }
    if let Some(id) = alert["alertId"].as_str() {
        url += &format!("&_q={}", kuery(&format!("id:\"{id}\"")));
    }
    url += &format!(
        "&_g={}",
        encode(&format!(
            "(time:(from:'{}',to:'{}'))",
            iso(t - w),
            iso(t + w)
        ))
    );
    url
}

fn alert_notification_body(a: &Value) -> String {
    let level = num(&a["level"]);
    let mut lines = vec![match a["ruleId"].as_str() {
        Some(r) => format!("Level {level} · Rule {r}"),
        None => format!("Level {level}"),
    }];
    match (a["agentName"].as_str(), a["agentId"].as_str()) {
        (Some(n), Some(i)) => lines.push(format!("Agent: {n} ({i})")),
        (Some(n), None) => lines.push(format!("Agent: {n}")),
        (None, Some(i)) => lines.push(format!("Agent: {i}")),
        _ => {}
    }
    if let Some(ip) = a["sourceIp"].as_str() {
        lines.push(format!("Source IP: {ip}"));
    }
    let ids: Vec<&str> = a["mitre"]["ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !ids.is_empty() {
        lines.push(format!("MITRE ATT&CK: {}", ids.join(", ")));
    }
    lines.join("\n")
}

/// The dashboard address for links: the external address, when it differs from the API's.
fn dashboard_url(c: &Context) -> Option<String> {
    let ext = c.integ.external_url.trim_end_matches('/');
    (!ext.is_empty()
        && ext != c.integ.url.trim_end_matches('/')
        && (ext.starts_with("http://") || ext.starts_with("https://")))
    .then(|| ext.to_string())
}

fn arg_u(a: &Value, k: &str, default: u64, min: u64, max: u64) -> u64 {
    a[k].as_f64()
        .map(|v| v as u64)
        .unwrap_or(default)
        .clamp(min, max)
}

// --- capabilities --------------------------------------------------------------------------------

async fn test(c: Ctx) -> R<()> {
    let eps = endpoints(&c);
    if eps.api.is_none() && eps.indexer.is_none() {
        return Err(Error::Unauthorized);
    }
    if let Some(api) = &eps.api {
        authenticate(&c, api).await?;
    }
    if eps.indexer.is_some() {
        indexer_search(&c, "wazuh-alerts-*", json!({ "size": 0 })).await?;
    }
    Ok(())
}

async fn agents_overview(c: Ctx) -> R<Value> {
    if endpoints(&c).api.is_some() {
        let select = "id,name,ip,status,version,lastKeepAlive,group,os.name,os.version,os.platform"
            .to_string();
        let (summary, agents) = futures::future::try_join(
            api_get(&c, "/agents/summary/status", &[]),
            api_get(
                &c,
                "/agents",
                &[
                    ("select", select),
                    ("sort", "+name".into()),
                    ("limit", MAX_AGENTS.to_string()),
                ],
            ),
        )
        .await?;
        return Ok(map_agents_from_api(&summary, &agents));
    }
    let latest = indexer_search(
        &c,
        "wazuh-monitoring-*",
        json!({ "size": 0, "aggs": { "latest": { "max": { "field": "timestamp" } } } }),
    )
    .await?;
    let Some(latest_ms) = latest["aggregations"]["latest"]["value"]
        .as_f64()
        .filter(|v| *v > 0.0)
        .map(|v| v as i64)
    else {
        return Ok(json!({
            "source": "indexer",
            "asOf": iso(now_ms()),
            "counts": { "total": 0, "active": 0, "disconnected": 0, "neverConnected": 0, "pending": 0 },
            "agents": [],
        }));
    };
    let snapshot = indexer_search(
        &c,
        "wazuh-monitoring-*",
        json!({
            "size": MAX_AGENTS,
            "sort": [{ "timestamp": { "order": "desc" } }],
            "_source": ["id", "name", "ip", "status", "version", "lastKeepAlive", "timestamp", "group", "os"],
            "query": { "range": { "timestamp": {
                "gte": iso(latest_ms - MONITORING_SNAPSHOT_WINDOW_MS),
                "lte": iso(latest_ms),
            } } },
        }),
    )
    .await?;
    Ok(map_agents_from_snapshot(&snapshot, latest_ms))
}

async fn recent_alerts(c: &Ctx, min_level: u64, limit: u64, hours: u64) -> R<Vec<Value>> {
    let v = indexer_search(
        c,
        "wazuh-alerts-*",
        json!({
            "size": limit,
            "sort": [{ "timestamp": { "order": "desc" } }],
            "_source": ALERT_SOURCE_FIELDS,
            "query": { "bool": { "filter": [
                { "range": { "rule.level": { "gte": min_level } } },
                { "range": { "timestamp": { "gte": format!("now-{hours}h") } } },
            ] } },
        }),
    )
    .await?;
    Ok(v["hits"]["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .map(map_alert)
        .collect())
}

async fn alerts_extra(c: Ctx, a: Value) -> R<Value> {
    let alerts = recent_alerts(
        &c,
        arg_u(&a, "minLevel", 7, 0, 16),
        arg_u(&a, "limit", 20, 1, 100),
        arg_u(&a, "hours", 24, 1, 720),
    )
    .await?;
    Ok(Value::Array(alerts))
}

async fn notifications(c: Ctx) -> R<Vec<Notification>> {
    let alerts = recent_alerts(
        &c,
        NOTIFICATION_MIN_LEVEL.into(),
        NOTIFICATION_LIMIT.into(),
        NOTIFICATION_WINDOW_HOURS.into(),
    )
    .await?;
    let dash = dashboard_url(&c);
    Ok(alerts
        .iter()
        .map(|a| Notification {
            id: a["id"].as_str().unwrap_or_default().to_string(),
            revision: None,
            time: super::util::date(&a["timestamp"]),
            title: opt_text(&a["description"]).unwrap_or_else(|| {
                format!("Wazuh rule {}", a["ruleId"].as_str().unwrap_or("alert"))
            }),
            body: alert_notification_body(a),
            href: dash.as_deref().map(|d| alert_dashboard_url(d, a)),
        })
        .collect())
}

fn alert_periods_query(range: &str, now: i64) -> Value {
    let d = range_ms(range);
    json!({
        "size": 0,
        "query": { "range": { "timestamp": { "gte": now - 2 * d, "lt": now, "format": "epoch_millis" } } },
        "aggs": { "periods": {
            "date_range": {
                "field": "timestamp",
                "format": "epoch_millis",
                "keyed": false,
                "ranges": [
                    { "key": "previous", "from": now - 2 * d, "to": now - d },
                    { "key": "current", "from": now - d, "to": now },
                ],
            },
            "aggs": { "severity": severity_agg(), "maxLevel": { "max": { "field": "rule.level" } } },
        } },
    })
}

/// (current, previous, maxLevel) from the periods aggregation.
fn map_alert_periods(v: &Value) -> (Value, Value, Value) {
    let b = buckets(&v["aggregations"]["periods"]);
    let find = |k: &str| {
        b.iter()
            .find(|x| x["key"] == k)
            .cloned()
            .unwrap_or(Value::Null)
    };
    let (cur, prev) = (find("current"), find("previous"));
    (
        severity_counts(&cur["severity"], num(&cur["doc_count"])),
        severity_counts(&prev["severity"], num(&prev["doc_count"])),
        cur["maxLevel"]["value"]
            .as_f64()
            .map(|v| json!(v))
            .unwrap_or(Value::Null),
    )
}

async fn security_summary(c: &Ctx, range: &'static str) -> R<Value> {
    let eps = endpoints(c);
    let (has_api, has_indexer) = (eps.api.is_some(), eps.indexer.is_some());
    if !has_api && !has_indexer {
        return Err(Error::Unauthorized);
    }
    let periods = async {
        if !has_indexer {
            return Ok(None);
        }
        indexer_search(c, "wazuh-alerts-*", alert_periods_query(range, now_ms()))
            .await
            .map(|v| Some(map_alert_periods(&v)))
    };
    let manager = async {
        if !has_api {
            return None;
        }
        api_get(c, "/manager/info", &[])
            .await
            .ok()
            .and_then(|d| opt_text(&d["affected_items"][0]["version"]))
    };
    let health = async {
        if !has_indexer {
            return None;
        }
        // Restricted indexer users may not read cluster health; that mustn't break the widget.
        indexer_get(c, "/_cluster/health")
            .await
            .ok()
            .and_then(|d| opt_text(&d["status"]))
    };
    let (periods, manager_version, indexer_health) = futures::join!(periods, manager, health);
    let periods = periods?;
    if !has_indexer && manager_version.is_none() {
        return Err(indexer_required());
    }
    let (alerts, previous, max_level) = match periods {
        Some((a, p, m)) => (a, p, m),
        None => (Value::Null, Value::Null, Value::Null),
    };
    Ok(json!({
        "range": range,
        "alerts": alerts,
        "previousAlerts": previous,
        "maxLevel": max_level,
        "managerVersion": manager_version,
        "indexerHealth": indexer_health,
    }))
}

async fn summary_extra(c: Ctx, a: Value) -> R<Value> {
    security_summary(&c, norm_range(&a["range"])).await
}

fn min_level_filter(min_level: u64) -> Vec<Value> {
    if min_level > 0 {
        vec![json!({ "range": { "rule.level": { "gte": min_level } } })]
    } else {
        vec![]
    }
}

async fn timeline(c: Ctx, a: Value) -> R<Value> {
    let range = norm_range(&a["range"]);
    let interval = a["interval"].as_str().unwrap_or("auto");
    let min_level = arg_u(&a, "minLevel", 0, 0, 16);
    let interval_ms = resolve_interval_ms(range, interval);
    let now = now_ms();
    // Query exactly the window (so totals match the summary) but align buckets to the
    // interval so they stay stable across refreshes.
    let window_start = now - range_ms(range);
    let end = (now + interval_ms - 1) / interval_ms * interval_ms;
    let start = window_start / interval_ms * interval_ms;
    let mut filter = vec![
        json!({ "range": { "timestamp": { "gte": window_start, "lte": now, "format": "epoch_millis" } } }),
    ];
    filter.extend(min_level_filter(min_level));
    let v = indexer_search(
        &c,
        "wazuh-alerts-*",
        json!({
            "size": 0,
            "track_total_hits": true,
            "query": { "bool": { "filter": filter } },
            "aggs": {
                "timeline": {
                    "date_histogram": {
                        "field": "timestamp",
                        "fixed_interval": format!("{}s", interval_ms / 1000),
                        "min_doc_count": 0,
                        "extended_bounds": { "min": start, "max": end - interval_ms },
                    },
                    "aggs": { "severity": severity_agg() },
                },
                "severity": severity_agg(),
            },
        }),
    )
    .await?;
    Ok(map_timeline(&v, range, interval_ms))
}

fn map_timeline(v: &Value, range: &str, interval_ms: i64) -> Value {
    let points: Vec<Value> = buckets(&v["aggregations"]["timeline"])
        .iter()
        .map(|b| {
            let s = severity_counts(&b["severity"], num(&b["doc_count"]));
            json!({ "timestamp": num(&b["key"]), "low": s["low"], "medium": s["medium"], "high": s["high"], "critical": s["critical"] })
        })
        .collect();
    json!({
        "range": range,
        "intervalMs": interval_ms,
        "totals": severity_counts(&v["aggregations"]["severity"], total_hits(&v["hits"]["total"])),
        "points": points,
    })
}

fn top_field(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "rules" => "rule.id",
        "agents" => "agent.name",
        "sourceIps" => "data.srcip",
        "mitreTactics" => "rule.mitre.tactic",
        "mitreTechniques" => "rule.mitre.technique",
        _ => return None,
    })
}

async fn top_list(c: Ctx, a: Value) -> R<Value> {
    let kind = a["kind"]
        .as_str()
        .filter(|k| top_field(k).is_some())
        .unwrap_or("rules")
        .to_string();
    let field = top_field(&kind).unwrap_or("rule.id");
    let range = norm_range(&a["range"]);
    let limit = arg_u(&a, "limit", 8, 1, 50);
    let min_level = arg_u(&a, "minLevel", 0, 0, 16);
    let mut sub = json!({
        "maxLevel": { "max": { "field": "rule.level" } },
        "agents": { "cardinality": { "field": "agent.id" } },
    });
    match kind.as_str() {
        "rules" => sub["label"] = json!({ "terms": { "field": "rule.description", "size": 1 } }),
        "agents" => sub["detail"] = json!({ "terms": { "field": "agent.id", "size": 1 } }),
        "mitreTechniques" => {
            sub["detail"] = json!({ "terms": { "field": "rule.mitre.id", "size": 6 } })
        }
        _ => {}
    }
    let mut filter = vec![json!({ "range": { "timestamp": { "gte": format!("now-{range}") } } })];
    filter.extend(min_level_filter(min_level));
    let v = indexer_search(
        &c,
        "wazuh-alerts-*",
        json!({
            "size": 0,
            "track_total_hits": true,
            "query": { "bool": { "filter": filter } },
            "aggs": {
                "top": { "terms": { "field": field, "size": limit }, "aggs": sub },
                "withField": { "filter": { "exists": { "field": field } } },
            },
        }),
    )
    .await?;
    Ok(map_top_list(&v, &kind, range))
}

fn map_top_list(v: &Value, kind: &str, range: &str) -> Value {
    let aggs = &v["aggregations"];
    let entries: Vec<Value> = buckets(&aggs["top"])
        .iter()
        .map(|b| {
            let key = super::util::text(&b["key"]);
            let mut label = key.clone();
            let mut detail = Value::Null;
            match kind {
                "rules" => {
                    if let Some(l) = buckets(&b["label"]).first() {
                        label = super::util::text(&l["key"]);
                    }
                    detail = json!(key);
                }
                "agents" => detail = buckets(&b["detail"]).first().map(|d| json!(super::util::text(&d["key"]))).unwrap_or(Value::Null),
                "mitreTechniques" => {
                    // Names and ids are parallel arrays; the id that always co-occurs belongs to it.
                    detail = buckets(&b["detail"])
                        .iter()
                        .find(|d| d["doc_count"] == b["doc_count"])
                        .map(|d| json!(super::util::text(&d["key"])))
                        .unwrap_or(Value::Null)
                }
                _ => {}
            }
            json!({
                "key": key,
                "label": label,
                "detail": detail,
                "count": num(&b["doc_count"]),
                "maxLevel": b["maxLevel"]["value"].as_f64().map(|x| json!(x)).unwrap_or(Value::Null),
                "agents": if kind == "agents" { Value::Null } else { json!(num(&b["agents"]["value"])) },
            })
        })
        .collect();
    let total = if aggs["withField"]["doc_count"].is_number() {
        num(&aggs["withField"]["doc_count"])
    } else {
        total_hits(&v["hits"]["total"])
    };
    json!({
        "kind": kind,
        "range": range,
        "total": total,
        "others": num(&aggs["top"]["sum_other_doc_count"]),
        "entries": entries,
    })
}

async fn vulnerabilities(c: Ctx, a: Value) -> R<Value> {
    let cve_limit = arg_u(&a, "cveLimit", 8, 1, 50);
    let agent_limit = arg_u(&a, "agentLimit", 5, 1, 50);
    let by_score = a["cveOrder"].as_str() != Some("agents");
    let severities: Option<&[&str]> = match a["minSeverity"].as_str() {
        Some("medium") => Some(&["Medium", "High", "Critical"]),
        Some("high") => Some(&["High", "Critical"]),
        Some("critical") => Some(&["Critical"]),
        _ => None,
    };
    let order = if by_score {
        json!([{ "maxScore": "desc" }, { "agents": "desc" }])
    } else {
        json!([{ "agents": "desc" }, { "maxScore": "desc" }])
    };
    let cve_filter = match severities {
        Some(s) => json!({ "terms": { "vulnerability.severity": s } }),
        None => json!({ "match_all": {} }),
    };
    let v = indexer_search(
        &c,
        "wazuh-states-vulnerabilities-*",
        json!({
            "size": 0,
            "track_total_hits": true,
            "aggs": {
                "severity": { "terms": { "field": "vulnerability.severity", "size": 10, "missing": "-" } },
                "agents": { "cardinality": { "field": "agent.id" } },
                "cves": {
                    "filter": cve_filter,
                    "aggs": { "top": {
                        "terms": { "field": "vulnerability.id", "size": cve_limit, "order": order },
                        "aggs": {
                            "maxScore": { "max": { "field": "vulnerability.score.base" } },
                            "agents": { "cardinality": { "field": "agent.id" } },
                            "severity": { "terms": { "field": "vulnerability.severity", "size": 1 } },
                            "packages": { "terms": { "field": "package.name", "size": 3 } },
                            "reference": { "terms": { "field": "vulnerability.scanner.reference", "size": 1 } },
                        },
                    } },
                },
                "topAgents": {
                    "terms": { "field": "agent.id", "size": agent_limit, "order": [{ "critical": "desc" }, { "high": "desc" }, { "_count": "desc" }] },
                    "aggs": {
                        "critical": { "filter": { "term": { "vulnerability.severity": "Critical" } } },
                        "high": { "filter": { "term": { "vulnerability.severity": "High" } } },
                        "name": { "terms": { "field": "agent.name", "size": 1 } },
                    },
                },
            },
        }),
    )
    .await?;
    Ok(map_vulnerabilities(&v))
}

fn map_vulnerabilities(v: &Value) -> Value {
    let aggs = &v["aggregations"];
    let (mut critical, mut high, mut medium, mut low, mut unscored) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for b in buckets(&aggs["severity"]) {
        let n = num(&b["doc_count"]);
        match super::util::text(&b["key"]).to_lowercase().as_str() {
            "critical" => critical += n,
            "high" => high += n,
            "medium" => medium += n,
            "low" => low += n,
            _ => unscored += n,
        }
    }
    let first_key = |x: &Value| buckets(x).first().map(|b| super::util::text(&b["key"]));
    let top_cves: Vec<Value> = buckets(&aggs["cves"]["top"])
        .iter()
        .map(|b| {
            json!({
                "id": super::util::text(&b["key"]),
                "severity": first_key(&b["severity"]).unwrap_or_else(|| "-".into()),
                "score": b["maxScore"]["value"].as_f64().map(|x| json!(x)).unwrap_or(Value::Null),
                "agents": num(&b["agents"]["value"]),
                "packages": buckets(&b["packages"]).iter().map(|p| super::util::text(&p["key"])).collect::<Vec<_>>(),
                "reference": first_key(&b["reference"]),
            })
        })
        .collect();
    let top_agents: Vec<Value> = buckets(&aggs["topAgents"])
        .iter()
        .map(|b| {
            let id = super::util::text(&b["key"]);
            json!({
                "id": id,
                "name": first_key(&b["name"]).unwrap_or_else(|| id.clone()),
                "total": num(&b["doc_count"]),
                "critical": num(&b["critical"]["doc_count"]),
                "high": num(&b["high"]["doc_count"]),
            })
        })
        .collect();
    json!({
        "counts": { "critical": critical, "high": high, "medium": medium, "low": low, "unscored": unscored },
        "total": total_hits(&v["hits"]["total"]),
        "affectedAgents": num(&aggs["agents"]["value"]),
        "topCves": top_cves,
        "topAgents": top_agents,
    })
}

async fn fim(c: Ctx, a: Value) -> R<Value> {
    let range = norm_range(&a["range"]);
    // Not unwrap_or: only these three events pass; anything else maps to the default.
    #[allow(clippy::manual_unwrap_or)]
    let event = match a["event"].as_str() {
        Some(e @ ("added" | "modified" | "deleted")) => e,
        _ => "all",
    };
    let limit = arg_u(&a, "limit", 20, 1, 100);
    let include_registry = a["includeRegistry"].as_bool().unwrap_or(true);
    let mut q = json!({
        "size": limit,
        "sort": [{ "timestamp": { "order": "desc" } }],
        "_source": [
            "id", "timestamp", "rule.level", "rule.description", "rule.groups", "agent.id", "agent.name",
            "syscheck.path", "syscheck.event", "syscheck.value_name", "syscheck.uname_after", "syscheck.audit.user.name",
        ],
        "query": { "bool": {
            "filter": [{ "term": { "rule.groups": "syscheck" } }, { "range": { "timestamp": { "gte": format!("now-{range}") } } }],
            "must_not": if include_registry { json!([]) } else { json!([{ "term": { "rule.groups": "syscheck_registry" } }]) },
        } },
        // The event filter only narrows the list; the header counts always show all three.
        "aggs": { "events": { "terms": { "field": "syscheck.event", "size": 5 } } },
    });
    if event != "all" {
        q["post_filter"] = json!({ "term": { "syscheck.event": event } });
    }
    let v = indexer_search(&c, "wazuh-alerts-*", q).await?;
    Ok(map_fim(&v, range))
}

fn map_fim(v: &Value, range: &str) -> Value {
    let mut counts = json!({ "added": 0, "modified": 0, "deleted": 0 });
    for b in buckets(&v["aggregations"]["events"]) {
        if let Some(k @ ("added" | "modified" | "deleted")) = b["key"].as_str() {
            counts[k] = json!(num(&b["doc_count"]));
        }
    }
    let entries: Vec<Value> = v["hits"]["hits"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|hit| {
            let s = &hit["_source"];
            let sc = &s["syscheck"];
            // Not unwrap_or: only these three events pass; anything else maps to the default.
            #[allow(clippy::manual_unwrap_or)]
            let event = match sc["event"].as_str() {
                Some(e @ ("added" | "modified" | "deleted")) => e,
                _ => "unknown",
            };
            let user = sc["uname_after"].as_str().or_else(|| sc["audit"]["user"]["name"].as_str());
            json!({
                "id": hit["_id"].as_str().unwrap_or_default(),
                "alertId": str_or_null(&s["id"]),
                "timestamp": s["timestamp"].as_str().map(str::to_string).unwrap_or_else(|| iso(0)),
                "event": event,
                "path": sc["path"].as_str().unwrap_or_default(),
                "valueName": str_or_null(&sc["value_name"]),
                "isRegistry": as_list(&s["rule"]["groups"]).iter().any(|g| g == "syscheck_registry"),
                "agentId": str_or_null(&s["agent"]["id"]),
                "agentName": str_or_null(&s["agent"]["name"]),
                "level": num(&s["rule"]["level"]),
                "description": s["rule"]["description"].as_str().unwrap_or_default(),
                "user": user,
            })
        })
        .collect();
    json!({ "range": range, "counts": counts, "entries": entries })
}

fn auth_failure_query() -> Value {
    json!({ "bool": {
        "should": [
            { "terms": { "rule.groups": ["authentication_failed", "authentication_failures", "invalid_login"] } },
            { "term": { "rule.mitre.id": "T1110" } },
        ],
        "minimum_should_match": 1,
    } })
}

fn brute_force_query() -> Value {
    json!({ "bool": {
        "should": [{ "term": { "rule.groups": "authentication_failures" } }, { "term": { "rule.mitre.id": "T1110" } }],
        "minimum_should_match": 1,
    } })
}

async fn auth_failures(c: Ctx, a: Value) -> R<Value> {
    let hours = arg_u(&a, "hours", 24, 1, 720) as i64;
    let limit = arg_u(&a, "limit", 6, 1, 25);
    let bucket_hours = ((hours + 23) / 24).max(1);
    let bucket_ms = bucket_hours * 3_600_000;
    let end = (now_ms() + bucket_ms - 1) / bucket_ms * bucket_ms;
    let start = end - ((hours + bucket_hours - 1) / bucket_hours) * bucket_ms;
    let histogram = json!({ "date_histogram": {
        "field": "timestamp",
        "fixed_interval": format!("{bucket_hours}h"),
        "min_doc_count": 0,
        "extended_bounds": { "min": start, "max": end - bucket_ms },
    } });
    let v = indexer_search(
        &c,
        "wazuh-alerts-*",
        json!({
            "size": 0,
            "track_total_hits": true,
            "query": { "bool": { "filter": [
                { "range": { "timestamp": { "gte": start, "lt": end, "format": "epoch_millis" } } },
                auth_failure_query(),
            ] } },
            "aggs": {
                "bruteForce": { "filter": brute_force_query() },
                "sourceIps": { "cardinality": { "field": "data.srcip" } },
                "series": histogram,
                "agents": {
                    "terms": { "field": "agent.name", "size": limit },
                    "aggs": {
                        "bruteForce": { "filter": brute_force_query() },
                        "id": { "terms": { "field": "agent.id", "size": 1 } },
                        "series": histogram,
                        "sourceIps": { "terms": { "field": "data.srcip", "size": 3 } },
                        "lastSeen": { "max": { "field": "timestamp" } },
                    },
                },
            },
        }),
    )
    .await?;
    Ok(map_auth_failures(&v, hours))
}

fn map_auth_failures(v: &Value, hours: i64) -> Value {
    let aggs = &v["aggregations"];
    let total = total_hits(&v["hits"]["total"]);
    let brute = num(&aggs["bruteForce"]["doc_count"]);
    let series = |x: &Value| {
        buckets(x)
            .iter()
            .map(|b| num(&b["doc_count"]))
            .collect::<Vec<_>>()
    };
    let agents: Vec<Value> = buckets(&aggs["agents"])
        .iter()
        .map(|b| {
            let t = num(&b["doc_count"]);
            let bf = num(&b["bruteForce"]["doc_count"]);
            json!({
                "agentId": buckets(&b["id"]).first().map(|x| json!(super::util::text(&x["key"]))).unwrap_or(Value::Null),
                "agentName": super::util::text(&b["key"]),
                "total": t,
                "bruteForce": bf,
                "failed": t - bf,
                "series": series(&b["series"]),
                "topSourceIps": buckets(&b["sourceIps"]).iter().map(|ip| json!({ "ip": super::util::text(&ip["key"]), "count": num(&ip["doc_count"]) })).collect::<Vec<_>>(),
                "lastSeen": b["lastSeen"]["value"].as_f64().map(|ms| json!(iso(ms as i64))).unwrap_or(Value::Null),
            })
        })
        .collect();
    json!({
        "hours": hours,
        "totals": { "total": total, "bruteForce": brute, "failed": total - brute, "sourceIps": num(&aggs["sourceIps"]["value"]) },
        "series": series(&aggs["series"]),
        "agents": agents,
    })
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    // Alert counts need the indexer; agent counts still work with server API credentials only.
    let (agents, summary) = futures::join!(agents_overview(c.clone()), security_summary(&c, "24h"));
    let agents = agents?;
    let alerts = summary
        .ok()
        .map(|s| s["alerts"].clone())
        .filter(|a| a.is_object());
    let alert = |k: &str| {
        alerts
            .as_ref()
            .map(|a| thousands(num(&a[k])))
            .unwrap_or_else(|| "–".into())
    };
    let counts = &agents["counts"];
    Ok(vec![
        stat("Agents", thousands(num(&counts["total"]))),
        stat("Active agents", thousands(num(&counts["active"]))),
        stat(
            "Disconnected agents",
            thousands(num(&counts["disconnected"])),
        ),
        stat("Alerts (24h)", alert("total")),
        stat("High alerts (24h)", alert("high")),
        stat("Critical alerts (24h)", alert("critical")),
    ])
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        let eps = endpoints(&c);
        let api = eps.api.as_ref().ok_or(Error::Unauthorized)?;
        Ok(req.bearer_auth(api_token(&c, api).await?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_agents_from_api() {
        let summary = json!({ "connection": { "active": 2, "disconnected": 1, "never_connected": 0, "pending": 0, "total": 3 } });
        let agents = json!({ "affected_items": [
            { "id": "000", "name": "manager", "status": "active" },
            { "id": "001", "name": "web", "ip": "10.0.0.5", "status": "active", "version": "Wazuh v4.9.0",
              "lastKeepAlive": "2026-01-01T00:00:00Z", "group": ["default", "web"],
              "os": { "name": "Ubuntu", "version": "22.04", "platform": "Ubuntu" } },
            { "id": "002", "status": "disconnected" },
        ], "total_affected_items": 3 });
        let v = map_agents_from_api(&summary, &agents);
        assert_eq!(v["source"], "api");
        assert_eq!(v["counts"]["total"], 3.0);
        assert_eq!(v["counts"]["neverConnected"], 0.0);
        let list = v["agents"].as_array().unwrap();
        assert_eq!(list.len(), 2, "manager 000 is hidden");
        assert_eq!(list[0]["version"], "v4.9.0");
        assert_eq!(list[0]["osPlatform"], "ubuntu");
        assert_eq!(list[0]["groups"], json!(["default", "web"]));
        assert_eq!(list[1]["name"], "002");
        assert_eq!(list[1]["ip"], Value::Null);
    }

    #[test]
    fn maps_agents_from_snapshot() {
        let hits = json!({ "hits": { "hits": [
            { "_id": "a", "_source": { "id": "002", "name": "zeta", "status": "pending", "group": "default" } },
            { "_id": "b", "_source": { "id": "001", "name": "alpha", "status": "active" } },
            { "_id": "c", "_source": { "id": "001", "name": "alpha", "status": "disconnected" } },
            { "_id": "d", "_source": { "id": "000", "name": "manager" } },
        ] } });
        let v = map_agents_from_snapshot(&hits, 1_700_000_000_000);
        assert_eq!(v["source"], "indexer");
        assert_eq!(
            v["counts"],
            json!({ "total": 2, "active": 1, "disconnected": 0, "neverConnected": 0, "pending": 1 })
        );
        assert_eq!(v["agents"][0]["name"], "alpha");
        assert_eq!(v["agents"][1]["groups"], json!(["default"]));
    }

    #[test]
    fn maps_alerts_and_notifications() {
        let hit = json!({ "_id": "x1", "_source": {
            "id": "1790466949.5285465", "timestamp": "2026-01-01T12:00:00.000Z",
            "rule": { "id": "5710", "level": 12, "description": "sshd: brute force", "groups": ["sshd", "authentication_failures"],
                      "mitre": { "id": ["T1110"], "tactic": ["Credential Access"], "technique": ["Brute Force"] } },
            "agent": { "id": "001", "name": "web" }, "data": { "srcip": "203.0.113.9" } } });
        let a = map_alert(&hit);
        assert_eq!(a["level"], 12.0);
        assert_eq!(a["mitre"]["techniques"], json!(["Brute Force"]));
        assert_eq!(a["sourceIp"], "203.0.113.9");
        assert_eq!(
            alert_notification_body(&a),
            "Level 12 · Rule 5710\nAgent: web (001)\nSource IP: 203.0.113.9\nMITRE ATT&CK: T1110"
        );
        let url = alert_dashboard_url("https://wazuh.example.com/", &a);
        assert!(url.starts_with("https://wazuh.example.com/app/threat-hunting#/overview/?tab=general&tabView=events&agentId=001&_q="));
        assert!(url.contains("2026-01-01T11%3A55%3A00.000Z"));
        let empty = map_alert(&json!({ "_id": "y", "_source": {} }));
        assert_eq!(empty["timestamp"], "1970-01-01T00:00:00.000Z");
        assert_eq!(empty["groups"], json!([]));
    }

    #[test]
    fn maps_alert_periods() {
        let v = json!({ "aggregations": { "periods": { "buckets": [
            { "key": "previous", "doc_count": 10, "severity": { "buckets": [{ "key": "low", "doc_count": 10 }] }, "maxLevel": { "value": 5 } },
            { "key": "current", "doc_count": 7, "severity": { "buckets": [
                { "key": "low", "doc_count": 3 }, { "key": "medium", "doc_count": 2 }, { "key": "high", "doc_count": 1 }, { "key": "critical", "doc_count": 1 },
            ] }, "maxLevel": { "value": 15 } },
        ] } } });
        let (cur, prev, max) = map_alert_periods(&v);
        assert_eq!(
            cur,
            json!({ "total": 7.0, "low": 3.0, "medium": 2.0, "high": 1.0, "critical": 1.0 })
        );
        assert_eq!(prev["total"], 10.0);
        assert_eq!(max, 15.0);
    }

    #[test]
    fn timeline_intervals_and_mapping() {
        assert_eq!(resolve_interval_ms("24h", "auto"), 30 * 60_000);
        // 1 minute over 30 days would be 43,200 buckets: bumped to the smallest that fits 400.
        assert_eq!(resolve_interval_ms("30d", "1m"), 3 * 3_600_000);
        let v = json!({ "hits": { "total": { "value": 5, "relation": "eq" }, "hits": [] }, "aggregations": {
            "timeline": { "buckets": [{ "key": 1000, "doc_count": 5, "severity": { "buckets": [{ "key": "medium", "doc_count": 5 }] } }] },
            "severity": { "buckets": [{ "key": "medium", "doc_count": 5 }] } } });
        let t = map_timeline(&v, "24h", 1_800_000);
        assert_eq!(t["totals"]["total"], 5.0);
        assert_eq!(
            t["points"][0],
            json!({ "timestamp": 1000.0, "low": 0.0, "medium": 5.0, "high": 0.0, "critical": 0.0 })
        );
    }

    #[test]
    fn maps_top_lists() {
        let v = json!({ "hits": { "total": 40 }, "aggregations": {
            "top": { "sum_other_doc_count": 4, "buckets": [
                { "key": "5710", "doc_count": 30, "maxLevel": { "value": 10 }, "agents": { "value": 2 },
                  "label": { "buckets": [{ "key": "sshd: attempt to login using a non-existent user", "doc_count": 30 }] } },
            ] },
            "withField": { "doc_count": 34 } } });
        let t = map_top_list(&v, "rules", "24h");
        assert_eq!(t["total"], 34.0);
        assert_eq!(t["others"], 4.0);
        assert_eq!(
            t["entries"][0]["label"],
            "sshd: attempt to login using a non-existent user"
        );
        assert_eq!(t["entries"][0]["detail"], "5710");
        assert_eq!(t["entries"][0]["agents"], 2.0);

        let v = json!({ "hits": { "total": 9 }, "aggregations": { "top": { "buckets": [
            { "key": "Brute Force", "doc_count": 9, "maxLevel": { "value": null }, "agents": { "value": 1 },
              "detail": { "buckets": [{ "key": "T1078", "doc_count": 2 }, { "key": "T1110", "doc_count": 9 }] } },
        ] } } });
        let t = map_top_list(&v, "mitreTechniques", "7d");
        assert_eq!(t["entries"][0]["detail"], "T1110");
        assert_eq!(t["entries"][0]["maxLevel"], Value::Null);
        assert_eq!(t["total"], 9.0);
    }

    #[test]
    fn maps_vulnerabilities() {
        let v = json!({ "hits": { "total": { "value": 120 } }, "aggregations": {
            "severity": { "buckets": [{ "key": "Critical", "doc_count": 3 }, { "key": "High", "doc_count": 17 }, { "key": "-", "doc_count": 5 }, { "key": "Medium", "doc_count": 95 }] },
            "agents": { "value": 4 },
            "cves": { "doc_count": 120, "top": { "buckets": [
                { "key": "CVE-2024-1234", "doc_count": 4, "maxScore": { "value": 9.8 }, "agents": { "value": 3 },
                  "severity": { "buckets": [{ "key": "Critical", "doc_count": 4 }] },
                  "packages": { "buckets": [{ "key": "openssl", "doc_count": 4 }] },
                  "reference": { "buckets": [] } },
            ] } },
            "topAgents": { "buckets": [{ "key": "001", "doc_count": 50, "critical": { "doc_count": 2 }, "high": { "doc_count": 8 }, "name": { "buckets": [{ "key": "web", "doc_count": 50 }] } }] },
        } });
        let o = map_vulnerabilities(&v);
        assert_eq!(
            o["counts"],
            json!({ "critical": 3.0, "high": 17.0, "medium": 95.0, "low": 0.0, "unscored": 5.0 })
        );
        assert_eq!(o["total"], 120.0);
        assert_eq!(o["topCves"][0]["score"], 9.8);
        assert_eq!(o["topCves"][0]["packages"], json!(["openssl"]));
        assert_eq!(o["topCves"][0]["reference"], Value::Null);
        assert_eq!(o["topAgents"][0]["name"], "web");
    }

    #[test]
    fn maps_fim_and_auth_failures() {
        let v = json!({ "hits": { "hits": [
            { "_id": "f1", "_source": { "timestamp": "2026-01-01T00:00:00Z", "rule": { "level": 7, "description": "Registry value changed", "groups": ["ossec", "syscheck", "syscheck_registry"] },
              "syscheck": { "path": "HKEY_LOCAL_MACHINE\\Software", "event": "modified", "value_name": "Run", "audit": { "user": { "name": "alice" } } } } },
            { "_id": "f2", "_source": { "syscheck": { "event": "renamed" } } },
        ] }, "aggregations": { "events": { "buckets": [{ "key": "modified", "doc_count": 3 }, { "key": "added", "doc_count": 1 }] } } });
        let f = map_fim(&v, "24h");
        assert_eq!(
            f["counts"],
            json!({ "added": 1.0, "modified": 3.0, "deleted": 0 })
        );
        assert_eq!(f["entries"][0]["isRegistry"], true);
        assert_eq!(f["entries"][0]["user"], "alice");
        assert_eq!(f["entries"][1]["event"], "unknown");

        let v = json!({ "hits": { "total": { "value": 12 } }, "aggregations": {
            "bruteForce": { "doc_count": 2 }, "sourceIps": { "value": 3 },
            "series": { "buckets": [{ "key": 0, "doc_count": 4 }, { "key": 1, "doc_count": 8 }] },
            "agents": { "buckets": [{ "key": "web", "doc_count": 12, "bruteForce": { "doc_count": 2 }, "id": { "buckets": [{ "key": "001", "doc_count": 12 }] },
                "series": { "buckets": [{ "key": 0, "doc_count": 4 }] }, "sourceIps": { "buckets": [{ "key": "198.51.100.1", "doc_count": 10 }] },
                "lastSeen": { "value": 0 } }] } } });
        let a = map_auth_failures(&v, 24);
        assert_eq!(
            a["totals"],
            json!({ "total": 12.0, "bruteForce": 2.0, "failed": 10.0, "sourceIps": 3.0 })
        );
        assert_eq!(a["series"], json!([4.0, 8.0]));
        assert_eq!(a["agents"][0]["agentId"], "001");
        assert_eq!(a["agents"][0]["topSourceIps"][0]["ip"], "198.51.100.1");
        assert_eq!(a["agents"][0]["lastSeen"], "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn encodes_like_encode_uri_component() {
        assert_eq!(encode("a b:'c'!"), "a%20b%3A'c'!");
        assert_eq!(
            kuery("id:\"1\""),
            "(filters%3A!()%2Cquery%3A(language%3Akuery%2Cquery%3A'id%3A%221%22'))"
        );
    }
}
