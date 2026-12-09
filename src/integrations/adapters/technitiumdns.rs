//! Technitium DNS: blocking summary and blocking on/off.
//! Ported from Homarr's technitium/technitium-integration.ts and technitium-types.ts.
//!
//! Authenticates with an API token, or logs in with a username and password for a session
//! token. Version 15 takes the token as a bearer header; older versions take `?token=`.
//! Technitium always answers HTTP 200 and says what happened in the body's `status`:
//! "ok", "invalid-token" (expired session or bad token) or "error".

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use chrono::Utc;
use serde_json::Value;

use super::util::{date, num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("technitiumDns", AdapterAuth::Dynamic(http_auth));
    r.test.insert("technitiumDns", |c| Box::pin(test(c)));
    r.dns_summary
        .insert("technitiumDns", |c| Box::pin(summary(c)));
    r.dns_toggle
        .insert("technitiumDns", |c, t| Box::pin(toggle(c, t)));
    r.stats.insert("technitiumDns", |c| Box::pin(stats(c)));
}

const LOGIN: &str = "/api/user/login";
const LOGOUT: &str = "/api/user/logout";
const STATS: &str = "/api/dashboard/stats/get";
const SETTINGS_GET: &str = "/api/settings/get";
const SETTINGS_SET: &str = "/api/settings/set";
const TEMPORARY_DISABLE: &str = "/api/settings/temporaryDisableBlocking";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Version {
    /// Bearer header (Technitium 15 and later).
    V15,
    /// `?token=` query parameter.
    Legacy,
}

#[derive(Clone, Debug)]
struct Session {
    /// The session token; empty for API tokens, which are read from the secret.
    token: String,
    version: Version,
}

/// Sessions (and, for API tokens, the detected version) by integration id.
static SESSIONS: LazyLock<Mutex<HashMap<String, Session>>> = LazyLock::new(Default::default);

fn stored(c: &Ctx) -> Option<Session> {
    SESSIONS.lock().unwrap().get(&c.integ.id).cloned()
}

fn store(c: &Ctx, s: Option<Session>) {
    let mut m = SESSIONS.lock().unwrap();
    match s {
        Some(s) => m.insert(c.integ.id.clone(), s),
        None => m.remove(&c.integ.id),
    };
}

fn api_key(c: &Ctx) -> Option<&str> {
    c.secret("apiKey").ok()
}

/// "15.0" and later use bearer tokens.
fn parse_version(info: Option<&str>) -> Version {
    let major: u32 = info
        .and_then(|v| v.split('.').next())
        .and_then(|m| m.parse().ok())
        .unwrap_or(0);
    if major >= 15 {
        Version::V15
    } else {
        Version::Legacy
    }
}

fn body_status(v: &Value) -> &str {
    v["status"].as_str().unwrap_or("error")
}

async fn request(
    c: &Ctx,
    path: &str,
    params: &[(&str, &str)],
    s: &Session,
    token: &str,
) -> R<Value> {
    let mut req = c.get(path).query(params);
    if !token.is_empty() {
        req = match s.version {
            Version::V15 => req.bearer_auth(token),
            Version::Legacy => req.query(&[("token", token)]),
        };
    }
    c.json(req).await
}

/// API tokens: probe the stats endpoint with a bearer header. Only version 15 accepts it;
/// older versions answer "error". Network errors fall back to version 15.
async fn detect_version(c: &Ctx, key: &str) -> Version {
    match c
        .json::<Value>(c.get(STATS).query(&[("type", "LastHour")]).bearer_auth(key))
        .await
    {
        Ok(v) if body_status(&v) == "error" => Version::Legacy,
        _ => Version::V15,
    }
}

/// Log in with the username and password; the server's version decides how to send the token.
async fn login(c: &Ctx) -> R<Session> {
    let creds = [
        ("user", c.secret("username")?),
        ("pass", c.secret("password")?),
        ("includeInfo", "true"),
    ];
    let mut res = c.get(LOGIN).query(&creds).send().await?;
    if res.status() == reqwest::StatusCode::NOT_FOUND {
        res = c.get("/api/login").query(&creds).send().await?;
    }
    let v: Value = res.json().await.map_err(|_| Error::Unauthorized)?;
    parse_login(&v)
}

fn parse_login(v: &Value) -> R<Session> {
    if body_status(v) != "ok" || !v["token"].is_string() {
        return Err(Error::Unauthorized);
    }
    Ok(Session {
        token: text(&v["token"]),
        version: parse_version(v["info"]["version"].as_str()),
    })
}

/// The token to use and how, logging in or probing when nothing is stored yet.
async fn acquire(c: &Ctx) -> R<(Session, String)> {
    if let Some(key) = api_key(c) {
        let s = match stored(c) {
            Some(s) => s,
            None => {
                let s = Session {
                    token: String::new(),
                    version: detect_version(c, key).await,
                };
                store(c, Some(s.clone()));
                s
            }
        };
        return Ok((s, key.to_string()));
    }
    if let Some(s) = stored(c) {
        let t = s.token.clone();
        return Ok((s, t));
    }
    let s = login(c).await?;
    store(c, Some(s.clone()));
    let t = s.token.clone();
    Ok((s, t))
}

/// Marker for "invalid-token" answers, so the caller can log in again once.
const EXPIRED: &str = "technitium token expired";

fn check_ok(v: &Value) -> R<()> {
    match body_status(v) {
        "ok" => Ok(()),
        "invalid-token" => Err(Error::Other(EXPIRED.into())),
        _ => Err(Error::Status(500)),
    }
}

/// Run `f`; when a session token has expired, log in again and run it once more.
async fn with_retry<T, F, Fut>(c: &Ctx, f: F) -> R<T>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = R<T>>,
{
    match f().await {
        Err(Error::Other(m)) if m == EXPIRED => {
            if api_key(c).is_some() {
                return Err(Error::Unauthorized);
            }
            store(c, None);
            let s = login(c).await?;
            store(c, Some(s));
            f().await.map_err(|e| {
                if matches!(&e, Error::Other(m) if m == EXPIRED) {
                    Error::Unauthorized
                } else {
                    e
                }
            })
        }
        other => other,
    }
}

async fn test(c: Ctx) -> R<()> {
    let (s, token) = match api_key(&c) {
        Some(key) => {
            let version = match stored(&c) {
                Some(s) => s.version,
                None => detect_version(&c, key).await,
            };
            (
                Session {
                    token: String::new(),
                    version,
                },
                key.to_string(),
            )
        }
        None => {
            let s = login(&c).await.map_err(|_| Error::Unauthorized)?;
            let t = s.token.clone();
            (s, t)
        }
    };
    if token.is_empty() {
        return Err(Error::Unauthorized);
    }
    let v = request(&c, STATS, &[("type", "LastHour")], &s, &token).await?;
    if body_status(&v) != "ok" {
        return Err(Error::Unauthorized);
    }
    // Free the session slot; API tokens have no session to release.
    if api_key(&c).is_none() {
        let _ = request(&c, LOGOUT, &[], &s, &token).await;
    }
    store(&c, None);
    Ok(())
}

async fn summary(c: Ctx) -> R<DnsHoleSummary> {
    with_retry(&c, || async {
        let (s, token) = acquire(&c).await?;
        let stats = request(&c, STATS, &[("type", "LastHour")], &s, &token).await?;
        check_ok(&stats)?;
        // Blocking status is optional: restricted users can't read settings.
        let settings = match request(&c, SETTINGS_GET, &[], &s, &token).await {
            Ok(v) if body_status(&v) == "invalid-token" => {
                return Err(Error::Other(EXPIRED.into()));
            }
            Ok(v) => Some(v),
            Err(_) => None,
        };
        map_summary(&stats, settings.as_ref())
    })
    .await
}

fn map_summary(stats: &Value, settings: Option<&Value>) -> R<DnsHoleSummary> {
    let s = &stats["response"]["stats"];
    if !s["totalQueries"].is_number() || !s["totalBlocked"].is_number() {
        return Err(Error::Parse("stats without totals".into()));
    }
    let queries = num(&s["totalQueries"]);
    let blocked = num(&s["totalBlocked"]);
    let status = settings.filter(|v| body_status(v) == "ok").and_then(|v| {
        let r = &v["response"];
        let enabled = r["enableBlocking"].as_bool()?;
        let paused_until = date(&r["temporaryDisableBlockingTill"]);
        Some(
            if enabled && !paused_until.is_some_and(|t| t > Utc::now()) {
                "enabled"
            } else {
                "disabled"
            }
            .to_string(),
        )
    });
    Ok(DnsHoleSummary {
        status,
        domains_being_blocked: num(&s["blockedZones"]) + num(&s["blockListZones"]),
        ads_blocked_today: blocked,
        ads_blocked_today_percentage: if queries > 0.0 {
            blocked / queries * 100.0
        } else {
            0.0
        },
        dns_queries_today: queries,
    })
}

async fn toggle(c: Ctx, t: DnsToggle) -> R<()> {
    with_retry(&c, || async {
        let (s, token) = acquire(&c).await?;
        let v = match t {
            DnsToggle::Enable => {
                request(&c, SETTINGS_SET, &[("enableBlocking", "true")], &s, &token).await?
            }
            // Timed disabling takes whole minutes; round seconds up.
            DnsToggle::Disable { duration: Some(d) } if d > 0 => {
                let minutes = d.div_ceil(60).to_string();
                request(
                    &c,
                    TEMPORARY_DISABLE,
                    &[("minutes", minutes.as_str())],
                    &s,
                    &token,
                )
                .await?
            }
            DnsToggle::Disable { .. } => {
                request(&c, SETTINGS_SET, &[("enableBlocking", "false")], &s, &token).await?
            }
        };
        check_ok(&v)
    })
    .await
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    Ok(summary(c).await?.stats())
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        let (s, token) = acquire(&c).await?;
        Ok(match s.version {
            Version::V15 => req.bearer_auth(token),
            Version::Legacy => req.query(&[("token", token)]),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn stats() -> Value {
        json!({ "status": "ok", "response": { "stats": {
            "totalQueries": 200, "totalBlocked": 50, "blockedZones": 10, "blockListZones": 90000
        }}})
    }

    #[test]
    fn versions() {
        assert_eq!(parse_version(Some("15.0")), Version::V15);
        assert_eq!(parse_version(Some("13.6")), Version::Legacy);
        assert_eq!(parse_version(None), Version::Legacy);
        let s =
            parse_login(&json!({ "status": "ok", "token": "abc", "info": { "version": "15.1" } }))
                .unwrap();
        assert_eq!((s.token.as_str(), s.version), ("abc", Version::V15));
        assert!(
            parse_login(
                &json!({ "status": "error", "errorMessage": "Invalid username or password" })
            )
            .is_err()
        );
    }

    #[test]
    fn maps_summary_and_status() {
        let on = json!({ "status": "ok", "response": { "enableBlocking": true, "temporaryDisableBlockingTill": null } });
        let s = map_summary(&stats(), Some(&on)).unwrap();
        assert_eq!(s.dns_queries_today, 200.0);
        assert_eq!(s.ads_blocked_today_percentage, 25.0);
        assert_eq!(s.domains_being_blocked, 90010.0);
        assert_eq!(s.status.as_deref(), Some("enabled"));

        let paused = json!({ "status": "ok", "response": { "enableBlocking": true, "temporaryDisableBlockingTill": "2999-01-01T00:00:00Z" } });
        assert_eq!(
            map_summary(&stats(), Some(&paused))
                .unwrap()
                .status
                .as_deref(),
            Some("disabled")
        );

        let denied = json!({ "status": "error", "errorMessage": "Access was denied." });
        assert_eq!(map_summary(&stats(), Some(&denied)).unwrap().status, None);
        assert_eq!(map_summary(&stats(), None).unwrap().status, None);
    }
}
