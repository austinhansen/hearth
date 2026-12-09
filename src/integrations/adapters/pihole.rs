//! Pi-hole: blocking summary and on/off, for both API generations.
//! Ported from Homarr's pi-hole/ (factory, v5 and v6).
//!
//! Pi-hole 6 serves `/api` and authenticates with a session (`sid`) obtained from the app
//! password; Pi-hole 5 serves `/admin/api.php` with the API token as `auth`. The public
//! `/api/info/login` answers 404 only on version 5, which is how the two are told apart.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use serde_json::{Value, json};

use super::util::{num, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("piHole", AdapterAuth::Dynamic(http_auth));
    r.test.insert("piHole", |c| Box::pin(test(c)));
    r.dns_summary.insert("piHole", |c| Box::pin(summary(c)));
    r.dns_toggle.insert("piHole", |c, t| Box::pin(toggle(c, t)));
    r.stats.insert("piHole", |c| Box::pin(stats(c)));
}

async fn is_v5(c: &Ctx) -> bool {
    matches!(c.get("/api/info/login").send().await, Ok(r) if r.status() == reqwest::StatusCode::NOT_FOUND)
}

// --- v6 sessions -------------------------------------------------------------------------

/// Sessions by integration id. Pi-hole allows only a handful at once, so reuse them.
static SESSIONS: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

async fn new_session(c: &Ctx) -> R<Option<String>> {
    if !c.has_secret("apiKey") {
        return Ok(None); // no password set on the Pi-hole
    }
    let v: Value = c
        .json(
            c.post("/api/auth")
                .json(&json!({ "password": c.secret("apiKey")? })),
        )
        .await?;
    if v["session"]["valid"] != true {
        return Err(Error::Unauthorized);
    }
    let sid = text(&v["session"]["sid"]);
    SESSIONS
        .lock()
        .unwrap()
        .insert(c.integ.id.clone(), sid.clone());
    Ok(Some(sid))
}

/// Send with the stored session, getting a new one if it expired.
async fn v6(c: &Ctx, method: reqwest::Method, path: &str, body: Option<Value>) -> R<Value> {
    let build = |sid: &Option<String>| {
        let mut req = c.request(method.clone(), path);
        if let Some(sid) = sid {
            req = req.header("sid", sid);
        }
        if let Some(b) = &body {
            req = req.json(b);
        }
        req
    };
    let stored = SESSIONS.lock().unwrap().get(&c.integ.id).cloned();
    if stored.is_some() {
        let res = build(&stored).send().await?;
        if res.status() != reqwest::StatusCode::UNAUTHORIZED {
            if !res.status().is_success() {
                return Err(Error::from_status(res.status()));
            }
            return Ok(res.json().await.unwrap_or(Value::Null));
        }
    }
    let sid = new_session(c).await?;
    c.json(build(&sid)).await
}

// --- capabilities --------------------------------------------------------------------------

async fn test(c: Ctx) -> R<()> {
    if is_v5(&c).await {
        let v: Value = c
            .json(
                c.get("/admin/api.php")
                    .query(&[("status", ""), ("auth", c.secret("apiKey")?)]),
            )
            .await?;
        // Pi-hole 5 answers a wrong token with an empty list.
        return if v.is_object() {
            Ok(())
        } else {
            Err(Error::Unauthorized)
        };
    }
    new_session(&c).await.map(|_| ())
}

async fn summary(c: Ctx) -> R<DnsHoleSummary> {
    if is_v5(&c).await {
        let v: Value = c
            .json(
                c.get("/admin/api.php")
                    .query(&[("summaryRaw", ""), ("auth", c.secret("apiKey")?)]),
            )
            .await?;
        return Ok(DnsHoleSummary {
            status: v["status"].as_str().map(str::to_string),
            domains_being_blocked: num(&v["domains_being_blocked"]),
            ads_blocked_today: num(&v["ads_blocked_today"]),
            ads_blocked_today_percentage: num(&v["ads_percentage_today"]),
            dns_queries_today: num(&v["dns_queries_today"]),
        });
    }
    let s = v6(&c, reqwest::Method::GET, "/api/stats/summary", None).await?;
    let b = v6(&c, reqwest::Method::GET, "/api/dns/blocking", None).await?;
    Ok(DnsHoleSummary {
        status: b["blocking"].as_str().map(str::to_string),
        domains_being_blocked: num(&s["gravity"]["domains_being_blocked"]),
        ads_blocked_today: num(&s["queries"]["blocked"]),
        ads_blocked_today_percentage: num(&s["queries"]["percent_blocked"]),
        dns_queries_today: num(&s["queries"]["total"]),
    })
}

async fn toggle(c: Ctx, t: DnsToggle) -> R<()> {
    if is_v5(&c).await {
        let key = c.secret("apiKey")?;
        let req = match t {
            DnsToggle::Enable => c
                .get("/admin/api.php")
                .query(&[("enable", ""), ("auth", key)]),
            DnsToggle::Disable { duration } => {
                let d = duration.map(|d| d.to_string()).unwrap_or_default();
                c.get("/admin/api.php")
                    .query(&[("disable", d.as_str()), ("auth", key)])
            }
        };
        return c.ok(req).await;
    }
    let body = match t {
        DnsToggle::Enable => json!({ "blocking": true }),
        DnsToggle::Disable { duration } => json!({ "blocking": false, "timer": duration }),
    };
    v6(&c, reqwest::Method::POST, "/api/dns/blocking", Some(body))
        .await
        .map(|_| ())
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    Ok(summary(c).await?.stats())
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        if is_v5(&c).await {
            return Ok(req.query(&[("auth", c.secret("apiKey")?)]));
        }
        // Reuse the stored session while Pi-hole still accepts it; it allows only a few.
        let stored = SESSIONS.lock().unwrap().get(&c.integ.id).cloned();
        let valid = match &stored {
            Some(sid) => matches!(
                c.json::<Value>(c.get("/api/auth").header("sid", sid)).await,
                Ok(v) if v["session"]["valid"] == true
            ),
            None => false,
        };
        let sid = if valid {
            stored
        } else {
            new_session(&c).await?
        };
        Ok(match sid {
            Some(sid) => req.header("sid", sid),
            None => req,
        })
    })
}
