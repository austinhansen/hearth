//! UniFi controller: WAN, web, Wi-Fi, LAN and VPN health across all sites, for the network
//! controller widgets. Ported from Homarr's unifi-controller/unifi-controller-integration.ts
//! (which drives the `node-unifi` client).
//!
//! The controller is always reached over HTTPS. Without a port in the address, it tries
//! 443 (UniFi OS consoles) and then 8443 (self-hosted controllers), moving on only when the
//! first can't be reached. UniFi OS logs in at `/api/auth/login` and serves the network
//! API under `/proxy/network`; older controllers log in at `/api/login`. The session is a
//! cookie (plus a CSRF token on UniFi OS), kept for five minutes.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use reqwest::{StatusCode, Url};
use serde_json::{Value, json};

use super::util::{bytes, num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("unifiController", AdapterAuth::Dynamic(http_auth));
    r.test.insert("unifiController", |c| Box::pin(test(c)));
    r.network_controller
        .insert("unifiController", |c| Box::pin(summary(c)));
    r.stats.insert("unifiController", |c| Box::pin(stats(c)));
}

#[derive(Clone)]
struct Session {
    /// `https://host:port`
    base: String,
    /// UniFi OS console: the network API lives under `/proxy/network`.
    unifi_os: bool,
    cookie: String,
    csrf: Option<String>,
    at: Instant,
}

static SESSIONS: LazyLock<Mutex<HashMap<String, Session>>> = LazyLock::new(Default::default);
const SESSION_TTL: Duration = Duration::from_secs(300);

/// `https://host:port` candidates for the integration's address.
fn bases(address: &str) -> R<Vec<String>> {
    let url =
        Url::parse(address).map_err(|_| Error::Other("The address isn't a valid URL.".into()))?;
    let host = url
        .host_str()
        .ok_or_else(|| Error::Other("The address has no host name.".into()))?;
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    let ports = match url.port() {
        Some(p) => vec![p],
        None => vec![443, 8443],
    };
    Ok(ports
        .into_iter()
        .map(|p| format!("https://{host}:{p}"))
        .collect())
}

async fn login_at(c: &Ctx, base: &str) -> R<Session> {
    let body = json!({ "username": c.secret("username")?, "password": c.secret("password")? });
    let post = |path: &str| {
        c.client
            .post(format!("{base}{path}"))
            .header("Accept", "application/json")
            .json(&body)
            .send()
    };
    let mut unifi_os = true;
    let mut res = post("/api/auth/login").await?;
    if res.status() == StatusCode::NOT_FOUND {
        unifi_os = false;
        res = post("/api/login").await?;
    }
    if !res.status().is_success() {
        return Err(Error::from_status(res.status()));
    }
    let cookie = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .filter_map(|c| c.split(';').next())
        .filter(|kv| !kv.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
    if cookie.is_empty() {
        return Err(Error::Other(
            "The UniFi controller didn't return a session cookie.".into(),
        ));
    }
    let csrf = res
        .headers()
        .get("x-csrf-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    Ok(Session {
        base: base.to_string(),
        unifi_os,
        cookie,
        csrf,
        at: Instant::now(),
    })
}

async fn login(c: &Ctx) -> R<Session> {
    let candidates = bases(&c.integ.url)?;
    let last = candidates.len() - 1;
    for (i, base) in candidates.iter().enumerate() {
        match login_at(c, base).await {
            // Only an unreachable port moves on; refused credentials don't.
            Err(Error::Connect | Error::Timeout) if i < last => continue,
            other => return other,
        }
    }
    Err(Error::Connect)
}

async fn session(c: &Ctx, fresh: bool) -> R<Session> {
    if !fresh {
        let stored = SESSIONS.lock().unwrap().get(&c.integ.id).cloned();
        if let Some(s) = stored.filter(|s| s.at.elapsed() < SESSION_TTL) {
            return Ok(s);
        }
    }
    let s = login(c).await?;
    SESSIONS
        .lock()
        .unwrap()
        .insert(c.integ.id.clone(), s.clone());
    Ok(s)
}

/// GET a network API path; answers the response status and the `data` list.
async fn api(c: &Ctx, path: &str) -> R<(StatusCode, Value)> {
    for fresh in [false, true] {
        let s = session(c, fresh).await?;
        let prefix = if s.unifi_os { "/proxy/network" } else { "" };
        let mut req = c
            .client
            .get(format!("{}{prefix}{path}", s.base))
            .header("Cookie", &s.cookie);
        if let Some(t) = &s.csrf {
            req = req.header("X-CSRF-Token", t);
        }
        let res = req.send().await?;
        let status = res.status();
        if status == StatusCode::UNAUTHORIZED && !fresh {
            continue;
        }
        if !status.is_success() {
            return Ok((status, Value::Null));
        }
        let v: Value = res.json().await?;
        return Ok((status, v["data"].clone()));
    }
    Err(Error::Unauthorized)
}

async fn sites(c: &Ctx) -> R<Vec<Value>> {
    match api(c, "/api/stat/sites").await? {
        (s, Value::Array(a)) if s.is_success() => Ok(a),
        (s, _) if !s.is_success() => Err(Error::from_status(s)),
        _ => Err(Error::Parse("expected a list of sites".into())),
    }
}

async fn test(c: Ctx) -> R<()> {
    sites(&c).await.map(|_| ())
}

fn subsystem<'a>(site: &'a Value, name: &str) -> R<&'a Value> {
    site["health"]
        .as_array()
        .and_then(|h| h.iter().find(|s| s["subsystem"] == name))
        .ok_or_else(|| Error::Parse(format!("subsystem {name} not found")))
}

/// Connected remote-access VPN users on a site; None when unknown.
async fn vpn_users(c: &Ctx, site: &Value) -> R<Option<f64>> {
    let name = site["name"].as_str().unwrap_or("default");
    let path = format!("/api/s/{}/stat/remoteuservpn", urlencode(name));
    match api(c, &path).await {
        Ok((s, Value::Array(a))) if s.is_success() => {
            Ok(if a.iter().all(|x| x["up"].is_boolean()) {
                Some(a.iter().filter(|x| x["up"] == true).count() as f64)
            } else {
                None
            })
        }
        // Older controllers lack the endpoint: fall back to the health figure.
        Ok((StatusCode::NOT_FOUND, _)) => Ok(Some(num(
            &subsystem(site, "vpn")?["remote_user_num_active"],
        ))),
        _ => Ok(None),
    }
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// A `NetworkControllerSummary`.
async fn summary(c: Ctx) -> R<Value> {
    let sites = sites(&c).await?;
    let counts = futures::future::join_all(sites.iter().map(|s| vpn_users(&c, s))).await;
    // A partial total can't describe the controller's connected users.
    let mut vpn: Option<f64> = Some(0.0);
    for n in counts {
        match n? {
            Some(n) => vpn = vpn.map(|v| v + n),
            None => vpn = None,
        }
    }
    map_summary(&sites, vpn)
}

fn map_summary(sites: &[Value], vpn_users: Option<f64>) -> R<Value> {
    let ok = |sub: &str| -> R<&'static str> {
        for s in sites {
            if subsystem(s, sub)?["status"] != "ok" {
                return Ok("disabled");
            }
        }
        Ok("enabled")
    };
    let values = |sub: &str, field: &str| -> R<Vec<f64>> {
        sites
            .iter()
            .map(|s| Ok(num(&subsystem(s, sub)?[field])))
            .collect()
    };
    let sum = |sub: &str, field: &str| -> R<f64> { Ok(values(sub, field)?.iter().sum()) };
    let max = |sub: &str, field: &str| -> R<f64> {
        Ok(values(sub, field)?.into_iter().fold(0.0, f64::max))
    };
    Ok(json!({
        "wanStatus": ok("wan")?,
        "wanThroughput": {
            "downloadBytesPerSecond": sum_wan_rate(sites, "rx_bytes-r"),
            "uploadBytesPerSecond": sum_wan_rate(sites, "tx_bytes-r"),
        },
        "www": {
            // Homarr reads the web status from the WAN subsystem too.
            "status": ok("wan")?,
            "latency": max("www", "latency")?,
            "ping": max("www", "speedtest_ping")?,
            "uptime": max("www", "uptime")?,
        },
        "wifi": { "status": ok("wlan")?, "users": sum("wlan", "num_user")?, "guests": sum("wlan", "num_guest")? },
        "lan": { "status": ok("lan")?, "users": sum("lan", "num_user")?, "guests": sum("lan", "num_guest")? },
        "vpn": { "status": ok("vpn")?, "users": vpn_users },
    }))
}

/// WAN bytes per second summed over all sites, from the WAN subsystem's `rx_bytes-r` or
/// `tx_bytes-r`. None when a site lacks a valid (non-negative) rate, since an incomplete total
/// would underreport the controller's traffic.
fn sum_wan_rate(sites: &[Value], field: &str) -> Option<f64> {
    if sites.is_empty() {
        return None;
    }
    let mut total = 0.0;
    for site in sites {
        let rate = site["health"]
            .as_array()
            .and_then(|h| h.iter().find(|s| s["subsystem"] == "wan"))
            .and_then(|wan| wan[field].as_f64())
            .filter(|r| *r >= 0.0)?;
        total += rate;
    }
    Some(total)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = summary(c).await?;
    Ok(vec![
        stat(
            "Wi-Fi clients",
            thousands(num(&s["wifi"]["users"]) + num(&s["wifi"]["guests"])),
        ),
        stat(
            "Wired clients",
            thousands(num(&s["lan"]["users"]) + num(&s["lan"]["guests"])),
        ),
        stat(
            "WAN latency",
            format!("{} ms", thousands(num(&s["www"]["latency"]))),
        ),
        stat("WAN download", wan_rate(&s, "downloadBytesPerSecond")),
        stat("WAN upload", wan_rate(&s, "uploadBytesPerSecond")),
    ])
}

fn wan_rate(summary: &Value, key: &str) -> String {
    summary["wanThroughput"][key]
        .as_f64()
        .map(|b| format!("{}/s", bytes(b)))
        .unwrap_or_else(|| "–".into())
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        let s = session(&c, false).await?;
        let mut req = req.header("Cookie", s.cookie);
        if let Some(t) = s.csrf {
            req = req.header("X-CSRF-Token", t);
        }
        Ok(req)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site(name: &str, wan_ok: bool, wifi_users: u32, latency: u32) -> Value {
        json!({ "name": name, "desc": name, "health": [
            { "subsystem": "wlan", "status": "ok", "num_user": wifi_users, "num_guest": 1, "num_iot": 0 },
            { "subsystem": "wan", "status": if wan_ok { "ok" } else { "error" }, "num_gw": 1 },
            { "subsystem": "www", "status": "ok", "latency": latency, "uptime": 3600, "speedtest_ping": 9, "xput_up": 40.1 },
            { "subsystem": "lan", "status": "ok", "num_user": 4, "num_guest": 0 },
            { "subsystem": "vpn", "status": "unknown", "remote_user_num_active": 2 }
        ]})
    }

    #[test]
    fn aggregates_sites() {
        let sites = [site("default", true, 10, 12), site("branch", false, 5, 30)];
        let s = map_summary(&sites, Some(3.0)).unwrap();
        assert_eq!(s["wanStatus"], "disabled");
        assert_eq!(s["www"]["latency"], 30.0);
        assert_eq!(s["www"]["ping"], 9.0);
        assert_eq!(
            s["wifi"],
            json!({ "status": "enabled", "users": 15.0, "guests": 2.0 })
        );
        assert_eq!(s["lan"]["users"], 8.0);
        assert_eq!(s["vpn"], json!({ "status": "disabled", "users": 3.0 }));
        assert_eq!(
            map_summary(&sites, None).unwrap()["vpn"]["users"],
            Value::Null
        );
    }

    /// Homarr's "aggregates WAN rates" cases: a missing or negative rate on any site makes the
    /// total unknown.
    #[test]
    fn aggregates_wan_rates() {
        let site = |name: &str, download: Value, upload: Value| {
            json!({ "name": name, "health": [
                { "subsystem": "wan", "status": "ok", "rx_bytes-r": download, "tx_bytes-r": upload },
                { "subsystem": "www", "status": "ok", "latency": 8, "speedtest_ping": 11, "uptime": 300 },
                { "subsystem": "wlan", "status": "ok", "num_user": 1, "num_guest": 0 },
                { "subsystem": "lan", "status": "ok", "num_user": 1, "num_guest": 0 },
                { "subsystem": "vpn", "status": "ok" }
            ]})
        };
        for (first, expected) in [
            (json!(1000), json!(3000.0)),
            (json!(0), json!(2000.0)),
            (Value::Null, Value::Null),
            (json!(-1), Value::Null),
        ] {
            let sites = [
                site("office", first, json!(0)),
                site("home", json!(2000), json!(500)),
            ];
            let s = map_summary(&sites, Some(0.0)).unwrap();
            assert_eq!(
                s["wanThroughput"],
                json!({ "downloadBytesPerSecond": expected, "uploadBytesPerSecond": 500.0 })
            );
            assert_eq!(s["www"]["latency"], 8.0);
        }
        assert_eq!(sum_wan_rate(&[], "rx_bytes-r"), None);
        let s = map_summary(&[site("a", json!(2048), Value::Null)], Some(0.0)).unwrap();
        assert_eq!(wan_rate(&s, "downloadBytesPerSecond"), "2.0 KB/s");
        assert_eq!(wan_rate(&s, "uploadBytesPerSecond"), "–");
    }

    #[test]
    fn missing_subsystem_is_an_error() {
        assert!(map_summary(&[json!({ "name": "x", "health": [] })], Some(0.0)).is_err());
    }

    #[test]
    fn addresses() {
        assert_eq!(
            bases("http://192.168.1.1").unwrap(),
            ["https://192.168.1.1:443", "https://192.168.1.1:8443"]
        );
        assert_eq!(
            bases("https://controller.lan:8443/manage").unwrap(),
            ["https://controller.lan:8443"]
        );
        assert_eq!(
            bases("https://192.168.1.1:10443").unwrap(),
            ["https://192.168.1.1:10443"]
        );
        assert_eq!(urlencode("my site"), "my%20site");
    }
}
