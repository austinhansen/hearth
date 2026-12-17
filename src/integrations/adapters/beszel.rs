//! Beszel: systems, alerts, alert history and historical stats, plus alert notifications.
//! Ported from Homarr's beszel/beszel-integration.ts and request-handler/src/beszel.ts.
//!
//! Beszel runs on PocketBase. A session token comes from
//! `POST /api/collections/users/auth-with-password` and goes in the `Authorization` header as
//! is (no "Bearer"). Beszel answers an expired token with 200 and an empty list rather than
//! 401, so sessions expire themselves from the token's `exp` claim, a minute early.
//!
//! Homarr's live mode streams one-second metrics over PocketBase's realtime SSE. Hearth has
//! no SSE client, so the stats widget polls the stored 1-minute records instead.
//!
//! Widget data goes through `extra`:
//! - `("beszel", "systems")` → `[BeszelSystemRow]`
//! - `("beszel", "alerts")` `{ includeHistory, maxHistoryItems }` → `{ alerts, history, systemNameMap }`
//! - `("beszel", "systemStats")` `{ systemId, timePeriod, includeDocker }` → `{ systemStats, containerStats }`

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use reqwest::Method;
use serde_json::{Map, Value, json};

use super::util::{num, opt_text, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("beszel", AdapterAuth::Dynamic(http_auth));
    r.test.insert("beszel", |c| Box::pin(test(c)));
    r.notifications
        .insert("beszel", |c| Box::pin(notifications(c)));
    r.stats.insert("beszel", |c| Box::pin(stats(c)));
    r.extra
        .insert(("beszel", "systems"), |c, _| Box::pin(systems_value(c)));
    r.extra
        .insert(("beszel", "alerts"), |c, a| Box::pin(alerts(c, a)));
    r.extra.insert(("beszel", "systemStats"), |c, a| {
        Box::pin(system_stats(c, a))
    });
}

const MEBIBYTE: f64 = 1024.0 * 1024.0;
/// Re-authenticate this long before the token lapses.
const EXPIRY_LEEWAY_MS: i64 = 60_000;

// --- sessions ----------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Session {
    token: String,
    /// Unix ms, from the token's `exp` claim.
    expires_at: Option<i64>,
}

fn is_expired(s: &Session, now_ms: i64) -> bool {
    s.expires_at.is_some_and(|e| e - EXPIRY_LEEWAY_MS <= now_ms)
}

/// Sessions by integration id and username.
static SESSIONS: LazyLock<Mutex<HashMap<String, Session>>> = LazyLock::new(Default::default);

fn session_key(c: &Ctx) -> String {
    format!(
        "{}:{}",
        c.integ.id,
        c.integ
            .secrets
            .get("username")
            .map(String::as_str)
            .unwrap_or("")
    )
}

/// Base64url (or standard base64) without a crate; padding optional.
fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u32);
    for ch in s.bytes() {
        let v = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'a'..=b'z' => ch - b'a' + 26,
            b'0'..=b'9' => ch - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The `exp` claim of a PocketBase token, as Unix ms.
fn token_expiration(token: &str) -> Option<i64> {
    let payload = token.split('.').nth(1)?;
    let v: Value = serde_json::from_slice(&base64_decode(payload)?).ok()?;
    v["exp"]
        .as_f64()
        .filter(|e| e.is_finite())
        .map(|e| (e * 1000.0) as i64)
}

async fn login(c: &Ctx) -> R<Session> {
    let body = json!({ "identity": c.secret("username")?, "password": c.secret("password")? });
    let v: Value = c
        .json(
            c.post("/api/collections/users/auth-with-password")
                .json(&body),
        )
        .await?;
    let token = text(&v["token"]);
    if token.is_empty() {
        return Err(Error::Unauthorized);
    }
    let expires_at = token_expiration(&token);
    if expires_at.is_some_and(|e| e <= chrono::Utc::now().timestamp_millis()) {
        return Err(Error::Other(
            "Beszel issued a sign-in token that has already expired. Check that the clocks on Hearth and Beszel agree.".into(),
        ));
    }
    Ok(Session { token, expires_at })
}

async fn session(c: &Ctx) -> R<Session> {
    let key = session_key(c);
    let now = chrono::Utc::now().timestamp_millis();
    if let Some(s) = SESSIONS.lock().unwrap().get(&key).cloned()
        && !is_expired(&s, now)
    {
        return Ok(s);
    }
    let s = login(c).await?;
    SESSIONS.lock().unwrap().insert(key, s.clone());
    Ok(s)
}

/// An authenticated call, signing in again once if the session was refused.
async fn call(
    c: &Ctx,
    method: Method,
    path: &str,
    query: &[(&str, String)],
    body: Option<Value>,
) -> R<Value> {
    let build = |token: &str| {
        let mut req = c
            .request(method.clone(), path)
            .header("Authorization", token)
            .query(query);
        if let Some(b) = &body {
            req = req.json(b);
        }
        req
    };
    let s = session(c).await?;
    let res = build(&s.token).send().await?;
    let res = if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        SESSIONS.lock().unwrap().remove(&session_key(c));
        let s = session(c).await?;
        build(&s.token).send().await?
    } else {
        res
    };
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    let bytes = res.bytes().await?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    Ok(serde_json::from_slice(&bytes)?)
}

async fn list(c: &Ctx, collection: &str, query: &[(&str, String)]) -> R<Vec<Value>> {
    let v = call(
        c,
        Method::GET,
        &format!("/api/collections/{collection}/records"),
        query,
        None,
    )
    .await?;
    Ok(items(&v))
}

fn items(v: &Value) -> Vec<Value> {
    v["items"].as_array().cloned().unwrap_or_default()
}

/// PocketBase filter strings quote values with single quotes.
fn escape_filter(v: &str) -> String {
    v.replace('\\', "\\\\").replace('\'', "\\'")
}

// --- API calls -----------------------------------------------------------------------------

async fn systems(c: &Ctx) -> R<Vec<Value>> {
    list(
        c,
        "systems",
        &[("perPage", "500".into()), ("sort", "-updated".into())],
    )
    .await
}

async fn system_details(c: &Ctx, id: &str) -> Option<Value> {
    call(
        c,
        Method::GET,
        &format!("/api/collections/system_details/records/{id}"),
        &[],
        None,
    )
    .await
    .ok()
}

async fn alert_history(c: &Ctx, per_page: usize, sort: &str) -> R<Vec<Value>> {
    list(
        c,
        "alerts_history",
        &[("sort", sort.into()), ("perPage", per_page.to_string())],
    )
    .await
}

// --- mapping -------------------------------------------------------------------------------

/// A three-number load average, or null.
fn triple(v: &Value) -> Value {
    match v.as_array() {
        Some(a) if a.len() == 3 => json!([num(&a[0]), num(&a[1]), num(&a[2])]),
        _ => Value::Null,
    }
}

/// Homarr's `BeszelSystemRow`: one system with its `info` summary and optional details.
pub fn system_row(system: &Value, details: Option<&Value>) -> Value {
    let info = &system["info"];
    let d = details.unwrap_or(&Value::Null);
    let name = text(&system["name"]);
    let efs: Map<String, Value> = info["efs"]
        .as_object()
        .map(|m| m.iter().map(|(k, v)| (k.clone(), json!(num(v)))).collect())
        .unwrap_or_default();
    let net = if info["bb"].is_number() {
        num(&info["bb"])
    } else {
        num(&info["b"]) * MEBIBYTE
    };
    let battery = match info["bat"].as_array() {
        Some(a) if a.len() >= 2 => json!([num(&a[0]), num(&a[1])]),
        _ => Value::Null,
    };
    let first_num = |vals: &[&Value]| vals.iter().find(|v| v.is_number()).map(|v| num(v));
    // `c` is the core count and `t` the thread count (`ct` is the connection type).
    let cores = cpu_count(&[&d["cores"], &info["c"]]);
    let threads = cpu_count(&[&info["t"], &d["threads"]]);
    let status = text(&system["status"]);
    let positive = |v: &Value| v.as_f64().is_some_and(|n| n > 0.0);
    // Paused and pending systems carry a summary of zeros, not a measurement.
    let has_sample = status == "up"
        || ["u", "cpu", "mp", "dp", "bb", "b"]
            .iter()
            .any(|k| positive(&info[*k]))
        || info["la"]
            .as_array()
            .is_some_and(|a| a.iter().any(positive))
        || !info["g"].is_null()
        || !info["dt"].is_null()
        || !info["bat"].is_null()
        || info["sv"].get(0).is_some_and(|v| !v.is_null())
        || info["efs"].as_object().is_some_and(|m| !m.is_empty());
    json!({
        "id": text(&system["id"]),
        "name": name,
        "status": status,
        "statusUpdatedAt": opt_text(&system["updated"]),
        "cpu": num(&info["cpu"]),
        "memory": num(&info["mp"]),
        "disk": num(&info["dp"]),
        "extraFilesystems": efs,
        "gpu": num(&info["g"]),
        "loadAvg": triple(&info["la"]),
        "netBytes": net,
        "temp": info["dt"].as_f64(),
        "battery": battery,
        "services": info["sv"].get(0).map(num).unwrap_or(0.0),
        "uptime": num(&info["u"]),
        "agentVersion": text(&info["v"]),
        "hostname": opt_text(&d["hostname"]).or_else(|| opt_text(&info["h"])).unwrap_or_else(|| name.clone()),
        "cpuModel": opt_text(&d["cpu"]).or_else(|| opt_text(&info["m"])).unwrap_or_else(|| "Unknown".into()),
        "cores": cores.or(threads).unwrap_or(1.0),
        "threads": threads,
        "memoryTotal": first_num(&[&d["memory"]]).unwrap_or(0.0),
        "osName": text(&d["os_name"]),
        // Which of the zeros above are measurements, for older summaries that use zero for
        // "not reported".
        "reportedMetrics": {
            "sample": has_sample,
            "cores": cores.is_some(),
            "gpu": !info["g"].is_null(),
            "netBytes": !info["bb"].is_null() || !info["b"].is_null(),
            "services": info["sv"].get(0).is_some_and(|v| !v.is_null()),
        },
    })
}

/// The first of `vals` that is a whole, positive CPU count.
fn cpu_count(vals: &[&Value]) -> Option<f64> {
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    vals.iter()
        .filter_map(|v| v.as_f64())
        .find(|n| *n > 0.0 && n.fract() == 0.0 && *n <= MAX_SAFE)
}

/// Alert history entries as notifications: newest first, at most 50, one per alert id.
pub fn history_notifications(
    c_external: impl Fn(&str) -> String,
    history: &[Value],
    systems: &[Value],
) -> Vec<Notification> {
    let names: HashMap<String, String> = systems
        .iter()
        .map(|s| (text(&s["id"]), text(&s["name"])))
        .collect();
    let mut by_id: HashMap<String, Notification> = HashMap::new();
    for a in history {
        let resolved = opt_text(&a["resolved"]);
        let Some(time) = pocketbase_date(&resolved.clone().unwrap_or_else(|| text(&a["created"])))
        else {
            continue;
        };
        let id = text(&a["id"]);
        if by_id
            .get(&id)
            .and_then(|n| n.time)
            .is_some_and(|t| t >= time)
        {
            continue;
        }
        let system = text(&a["system"]);
        let system_name = names
            .get(&system)
            .cloned()
            .unwrap_or_else(|| system.clone());
        let alert = text(&a["name"]);
        let body = if resolved.is_some() {
            format!("{alert} alert on {system_name} has been resolved.")
        } else {
            format!("{alert} alert triggered on {system_name}.")
        };
        by_id.insert(
            id.clone(),
            Notification {
                id,
                revision: None,
                time: Some(time),
                title: format!("{system_name}: {alert}"),
                body,
                href: Some(c_external(&format!("/system/{}", urlencode(&system)))),
            },
        );
    }
    let mut out: Vec<Notification> = by_id.into_values().collect();
    out.sort_by_key(|n| std::cmp::Reverse(n.time));
    out.truncate(50);
    out
}

/// PocketBase dates look like "2026-01-02 03:04:05.678Z".
pub fn pocketbase_date(s: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(&s.replacen(' ', "T", 1))
        .ok()
        .map(|d| d.with_timezone(&chrono::Utc))
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Record type and count for each time period, as Homarr's request handler sets them.
pub fn period_config(period: &str) -> (&'static str, usize) {
    match period {
        "1m" => ("1m", 60),
        "12h" => ("10m", 72),
        "24h" => ("20m", 72),
        "1w" => ("480m", 21),
        "30d" => ("480m", 90),
        _ => ("1m", 60), // "1h", the default
    }
}

// --- capabilities --------------------------------------------------------------------------

async fn test(c: Ctx) -> R<()> {
    let s = login(&c).await?;
    SESSIONS.lock().unwrap().insert(session_key(&c), s);
    Ok(())
}

async fn systems_value(c: Ctx) -> R<Value> {
    let list = systems(&c).await?;
    let rows = futures::future::join_all(list.iter().map(|s| {
        let c = c.clone();
        async move {
            let details = system_details(&c, &text(&s["id"])).await;
            system_row(s, details.as_ref())
        }
    }))
    .await;
    Ok(Value::Array(rows))
}

async fn alerts(c: Ctx, args: Value) -> R<Value> {
    let include_history = args["includeHistory"].as_bool().unwrap_or(true);
    let max = args["maxHistoryItems"].as_u64().unwrap_or(10).clamp(1, 100) as usize;
    let per_page = [("perPage", "500".to_string())];
    let alerts = list(&c, "alerts", &per_page);
    let history = async {
        if include_history {
            alert_history(&c, max, "-created").await
        } else {
            Ok(Vec::new())
        }
    };
    let (alerts, history, systems) = tokio::join!(alerts, history, systems(&c));
    let names: Map<String, Value> = systems
        .unwrap_or_default()
        .iter()
        .map(|s| (text(&s["id"]), json!(text(&s["name"]))))
        .collect();
    Ok(json!({ "alerts": alerts?, "history": history?, "systemNameMap": names }))
}

async fn system_stats(c: Ctx, args: Value) -> R<Value> {
    let system = args["systemId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Error::Other("Choose a system.".into()))?;
    let (kind, per_page) = period_config(args["timePeriod"].as_str().unwrap_or("1h"));
    let filter = format!(
        "system='{}' && type='{}'",
        escape_filter(system),
        escape_filter(kind)
    );
    let query = [
        ("filter", filter),
        ("sort", "-created".into()),
        ("perPage", per_page.to_string()),
    ];
    let docker = args["includeDocker"].as_bool().unwrap_or(true);
    let containers = async {
        // Homarr shows the system charts even when container stats fail.
        if docker {
            list(&c, "container_stats", &query)
                .await
                .unwrap_or_default()
        } else {
            Vec::new()
        }
    };
    let (system_stats, container_stats) =
        tokio::join!(list(&c, "system_stats", &query), containers);
    Ok(json!({ "systemStats": system_stats?, "containerStats": container_stats }))
}

async fn notifications(c: Ctx) -> R<Vec<Notification>> {
    // An older alert can be resolved after it leaves the newest-created page.
    let (created, resolved, systems) = tokio::try_join!(
        alert_history(&c, 50, "-created"),
        alert_history(&c, 50, "-resolved"),
        systems(&c)
    )?;
    let all: Vec<Value> = created.into_iter().chain(resolved).collect();
    Ok(history_notifications(|p| c.external_url(p), &all, &systems))
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let list = systems(&c).await?;
    let up = list.iter().filter(|s| s["status"] == "up").count();
    Ok(vec![
        stat("Systems", thousands(list.len() as f64)),
        stat("Up", thousands(up as f64)),
    ])
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move { Ok(req.header("Authorization", session(&c).await?.token)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64url(s: &str) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let b = s.as_bytes();
        let mut out = String::new();
        for chunk in b.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |acc, (i, &x)| acc | (u32::from(x) << (16 - 8 * i)));
            for i in 0..=chunk.len() {
                out.push(A[((n >> (18 - 6 * i)) & 63) as usize] as char);
            }
        }
        out
    }

    #[test]
    fn reads_token_expiry() {
        let token = format!(
            "header.{}.sig",
            b64url(r#"{"sub":"a>b?c>>","exp":1700000000}"#)
        );
        assert_eq!(token_expiration(&token), Some(1_700_000_000_000));
        assert_eq!(
            token_expiration(&format!("h.{}.s", b64url(r#"{"id":"u"}"#))),
            None
        );
        assert_eq!(
            token_expiration(&format!("h.{}.s", b64url(r#"{"exp":"soon"}"#))),
            None
        );
        assert_eq!(token_expiration("garbage"), None);
    }

    #[test]
    fn sessions_expire_early() {
        let now = 1_000_000_000;
        let s = |e: Option<i64>| Session {
            token: "t".into(),
            expires_at: e,
        };
        assert!(!is_expired(&s(None), now));
        assert!(!is_expired(&s(Some(now + 3_600_000)), now));
        assert!(is_expired(&s(Some(now + 30_000)), now));
        assert!(is_expired(&s(Some(now - 1)), now));
    }

    #[test]
    fn maps_system_rows() {
        let system = json!({
            "id": "abc", "name": "nas-01", "status": "up",
            "info": { "cpu": 12.5, "mp": 40.2, "dp": 61, "g": 3, "la": [0.5, 0.4, 0.3], "b": 2,
                      "dt": 38.5, "bat": [80, 1], "sv": [21, 24], "u": 86400, "v": "0.13.1",
                      "h": "nas", "m": "Xeon", "c": 4, "efs": { "/mnt/data": 72.5 } }
        });
        let row = system_row(&system, None);
        assert_eq!(row["netBytes"], json!(2.0 * MEBIBYTE));
        assert_eq!(row["loadAvg"], json!([0.5, 0.4, 0.3]));
        assert_eq!(row["services"], json!(21.0));
        assert_eq!(row["hostname"], "nas");
        assert_eq!(row["cores"], json!(4.0));
        assert_eq!(row["extraFilesystems"]["/mnt/data"], json!(72.5));
        assert_eq!(row["battery"], json!([80.0, 1.0]));
        let details = json!({ "hostname": "nas.local", "cpu": "Intel Xeon E-2388G", "cores": 8, "memory": 34359738368u64, "os_name": "Debian 12" });
        let row = system_row(
            &json!({ "id": "x", "name": "n", "status": "down", "info": { "bb": 1234, "u": 1, "v": "1" } }),
            Some(&details),
        );
        assert_eq!(row["netBytes"], json!(1234.0));
        assert_eq!(row["cpuModel"], "Intel Xeon E-2388G");
        assert_eq!(row["osName"], "Debian 12");
        assert_eq!(row["temp"], Value::Null);
        assert_eq!(row["loadAvg"], Value::Null);
    }

    #[test]
    fn reads_threads_and_reported_metrics() {
        // `t` is the thread count and `ct` the connection type, never a CPU count.
        let row = system_row(
            &json!({ "id": "a", "name": "a", "status": "up", "updated": "2026-01-02 03:04:05.000Z",
                     "info": { "c": 4, "t": 8, "ct": 2, "cpu": 0 } }),
            None,
        );
        assert_eq!(row["cores"], json!(4.0));
        assert_eq!(row["threads"], json!(8.0));
        assert_eq!(row["statusUpdatedAt"], "2026-01-02 03:04:05.000Z");
        assert_eq!(
            row["reportedMetrics"],
            json!({ "sample": true, "cores": true, "gpu": false, "netBytes": false, "services": false })
        );
        // Without a core count the thread count stands in, and details win over the summary.
        let row = system_row(
            &json!({ "id": "a", "name": "a", "status": "up", "info": { "t": 6, "ct": 3 } }),
            None,
        );
        assert_eq!(
            (
                row["cores"].clone(),
                row["reportedMetrics"]["cores"].clone()
            ),
            (json!(6.0), json!(false))
        );
        let row = system_row(
            &json!({ "id": "a", "name": "a", "status": "up", "info": { "c": 0, "t": 2.5 } }),
            Some(&json!({ "cores": 12, "threads": 24 })),
        );
        assert_eq!(
            (row["cores"].clone(), row["threads"].clone()),
            (json!(12.0), json!(24.0))
        );
        // A paused system's summary of zeros is not a sample.
        let paused = |info: Value| {
            system_row(
                &json!({ "id": "p", "name": "p", "status": "paused", "info": info }),
                None,
            )["reportedMetrics"]["sample"]
                .clone()
        };
        assert_eq!(
            paused(json!({ "cpu": 0, "mp": 0, "la": [0, 0, 0], "u": 0 })),
            json!(false)
        );
        assert_eq!(paused(json!({ "cpu": 0, "u": 30 })), json!(true));
        assert_eq!(paused(json!({ "sv": [0, 1] })), json!(true));
    }

    #[test]
    fn history_becomes_notifications() {
        let systems = vec![json!({ "id": "s1", "name": "services" })];
        let history = vec![
            json!({ "id": "h1", "system": "s1", "name": "CPU", "created": "2026-01-02 03:04:05.000Z", "resolved": "" }),
            json!({ "id": "h2", "system": "s2", "name": "Disk", "created": "2026-01-01 00:00:00.000Z", "resolved": "2026-01-03 00:00:00.000Z" }),
            json!({ "id": "h1", "system": "s1", "name": "CPU", "created": "2026-01-02 03:04:05.000Z", "resolved": null }),
            json!({ "id": "bad", "system": "s1", "name": "CPU", "created": "", "resolved": null }),
        ];
        let n = history_notifications(|p| format!("http://b{p}"), &history, &systems);
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].id, "h2");
        assert_eq!(n[0].body, "Disk alert on s2 has been resolved.");
        assert_eq!(n[1].title, "services: CPU");
        assert_eq!(n[1].body, "CPU alert triggered on services.");
        assert_eq!(n[1].href.as_deref(), Some("http://b/system/s1"));
    }

    #[test]
    fn filters_and_periods() {
        assert_eq!(escape_filter("a'b\\c"), "a\\'b\\\\c");
        assert_eq!(period_config("30d"), ("480m", 90));
        assert_eq!(period_config("1h"), ("1m", 60));
        assert_eq!(base64_decode("aGk").unwrap(), b"hi");
    }
}
