//! The "minecraftServerStatus" widget: whether a Minecraft server is up and how many players
//! are on it, from a public status API (as Homarr does): mcsrvstat.us by default, or MCAPI.TR,
//! which also reports the version, latency, MOTD and a 24-hour player history.
//! Ported from Homarr's widgets/src/minecraft/server-status and
//! request-handler/src/minecraft-server-status.ts.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{self, Error};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

const MCAPI: &str = "provider=mcapi";
/// MCAPI.TR answers are small; anything bigger isn't one.
const MAX_MCAPI_BODY: usize = 1024 * 1024;

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("minecraftServerStatus", "Minecraft server status", "server")
            .describe("Whether a Minecraft server is online, and how many players are on it.")
            .size(1, 1)
            .refresh(300)
            .opt(Opt::text("title", "Title", "").help("Shown instead of the server address."))
            .opt(Opt::text("domain", "Server address", "hypixel.net"))
            .opt(Opt::switch("isBedrockServer", "Bedrock server", false))
            .opt(
                Opt::select(
                    "provider",
                    "Status provider",
                    "mcsrvstat",
                    &[("mcsrvstat", "mcsrvstat.us"), ("mcapi", "MCAPI.TR")],
                )
                .help("The public API that checks the server."),
            )
            // Only MCAPI.TR reports latency and player history.
            .opt(Opt::switch("showDetails", "Show version, latency and MOTD", false).when(MCAPI))
            .opt(
                Opt::switch("showHistory", "Show player history", false)
                    .help("Average players over the last 24 hours.")
                    .when(MCAPI),
            ),
    );
    r.data
        .insert("minecraftServerStatus", |c| Box::pin(data(c)));
}

/// A host name or IP, with an optional port. Anything else could change the API path.
fn valid_domain(d: &str) -> bool {
    !d.is_empty()
        && d.len() <= 255
        && d.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':' | b'_' | b'[' | b']')
        })
}

pub fn status_url(domain: &str, bedrock: bool) -> String {
    format!(
        "https://api.mcsrvstat.us{}/3/{domain}",
        if bedrock { "/bedrock" } else { "" }
    )
}

/// Homarr's response schema: offline, or online with players and an optional icon.
pub fn parse(v: &Value) -> Result<Value, String> {
    match v["online"].as_bool() {
        Some(false) => Ok(json!({ "online": false })),
        Some(true) => {
            let (online, max) = (
                v["players"]["online"].as_f64(),
                v["players"]["max"].as_f64(),
            );
            let (Some(online), Some(max)) = (online, max) else {
                return Err("The status service sent no player counts.".into());
            };
            Ok(
                json!({ "online": true, "players": { "online": online, "max": max }, "icon": v["icon"].as_str() }),
            )
        }
        None => Err("The status service sent something unexpected.".into()),
    }
}

fn encode(s: &str) -> String {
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

pub fn mcapi_status_url(domain: &str, bedrock: bool) -> String {
    format!(
        "https://mcapi.tr/api/v1/status/{}?bedrock={bedrock}",
        encode(domain)
    )
}

pub fn mcapi_history_url(domain: &str, bedrock: bool) -> String {
    format!(
        "https://mcapi.tr/api/v1/history/{}?period=24h&bedrock={bedrock}",
        encode(domain)
    )
}

/// An MCAPI.TR status answer (Homarr's mcApiStatusResponseSchema), in the widget's shape:
/// `{ online: false }` or `{ online: true, players?, stale?, icon?, version?, motd?, latencyMs? }`.
pub fn parse_mcapi_status(v: &Value) -> Result<Value, String> {
    match v["online"].as_bool() {
        Some(false) => Ok(json!({ "online": false })),
        Some(true) => {
            let mut out = json!({ "online": true });
            let players = &v["players"];
            if !players.is_null() {
                match (players["online"].as_f64(), players["max"].as_f64()) {
                    (Some(online), Some(max)) => {
                        out["players"] = json!({ "online": online, "max": max });
                    }
                    _ => return Err("The status service sent unreadable player counts.".into()),
                }
            }
            if let Some(stale) = v["stale"].as_bool() {
                out["stale"] = json!(stale);
            }
            // Only PNG data URLs; anything else is dropped rather than shown.
            if let Some(icon) = v["favicon"]
                .as_str()
                .filter(|f| f.starts_with("data:image/png;base64,"))
            {
                out["icon"] = json!(icon);
            }
            if let Some(version) = v["version"]["name"].as_str() {
                out["version"] = json!(version);
            }
            if let Some(lines) = v["motd"]["clean_lines"].as_array() {
                let motd: Vec<&str> = lines
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .collect();
                out["motd"] = json!(motd);
            }
            // Measured from the status API, not from Hearth.
            if let Some(ms) = v["roundTripLatency"].as_f64() {
                out["latencyMs"] = json!(ms);
            }
            Ok(out)
        }
        None => Err("The status service sent something unexpected.".into()),
    }
}

/// Average players per hour over the last 24 hours, oldest first; null where none were seen.
pub fn parse_mcapi_history(v: &Value) -> Result<Vec<Option<f64>>, String> {
    v["data"]["points"]
        .as_array()
        .ok_or_else(|| "The status service sent no player history.".to_string())?
        .iter()
        .map(|p| match &p["average_players"] {
            Value::Null => Ok(None),
            n => n
                .as_f64()
                .map(Some)
                .ok_or_else(|| "The status service sent an unreadable player history.".into()),
        })
        .collect()
}

/// A graph needs two consecutive hours with a value, since missing hours stay gaps.
pub fn has_drawable_history(history: &[Option<f64>]) -> bool {
    history.windows(2).any(|w| w[0].is_some() && w[1].is_some())
}

/// GET from MCAPI.TR. 404 is an answer too (an unreachable server, or one without history),
/// so it comes back as `(false, body)`.
async fn mcapi_get(client: reqwest::Client, url: String) -> Result<(bool, Value), Error> {
    let res = client.get(url).send().await?;
    let status = res.status();
    if status != reqwest::StatusCode::OK && status != reqwest::StatusCode::NOT_FOUND {
        return Err(Error::Other(format!(
            "MCAPI.TR answered with HTTP status {}.",
            status.as_u16()
        )));
    }
    let body = res.bytes().await?;
    if body.len() > MAX_MCAPI_BODY {
        return Err(Error::Parse("the answer is larger than 1 MB".into()));
    }
    let v = serde_json::from_slice(&body).unwrap_or(Value::Null);
    Ok((status == reqwest::StatusCode::OK, v))
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let domain = c.opt_str("domain").trim().to_lowercase();
    if !valid_domain(&domain) {
        return Err("Enter the server's address, like play.example.com or 10.0.0.5:25565.".into());
    }
    let bedrock = c.opt_bool("isBedrockServer");
    if c.opt_str("provider") == "mcapi" {
        return mcapi_data(&c, &domain, bedrock).await;
    }
    let url = status_url(&domain, bedrock);
    let client = c.st.client.clone();
    let v: Value = integrations::cached(
        format!("minecraft:{bedrock}:{domain}"),
        Duration::from_secs(60),
        async move {
            let res = integrations::send(client.get(url)).await?;
            res.json::<Value>().await.map_err(Error::from)
        },
    )
    .await
    .map_err(|e| format!("Can't reach the server status service: {e}"))?;
    parse(&v)
}

async fn mcapi_data(c: &WidgetCtx, domain: &str, bedrock: bool) -> Result<Value, String> {
    let url = mcapi_status_url(domain, bedrock);
    let client = c.st.client.clone();
    let (_, v) = integrations::cached(
        format!("minecraft:mcapi:{bedrock}:{domain}"),
        Duration::from_secs(60),
        mcapi_get(client, url),
    )
    .await
    .map_err(|e| format!("Can't reach the server status service: {e}"))?;
    let mut out = parse_mcapi_status(&v)?;
    if out["online"] == true && c.opt_bool("showHistory") {
        // A slow or failed history never holds the status back: it's simply left out.
        let url = mcapi_history_url(domain, bedrock);
        let client = c.st.client.clone();
        // The history is made of hourly averages, so it changes slowly.
        let history = integrations::cached(
            format!("minecraft:mcapi-history:{bedrock}:{domain}"),
            Duration::from_secs(300),
            mcapi_get(client, url),
        )
        .await
        .ok()
        .and_then(|(found, v)| {
            // Servers MCAPI.TR hasn't recorded yet have no history.
            if found {
                parse_mcapi_history(&v).ok()
            } else {
                Some(Vec::new())
            }
        });
        if let Some(h) = history.filter(|h| has_drawable_history(h)) {
            out["history"] = json!(h);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    #[test]
    fn parses_online_and_offline() {
        let on = json!({ "online": true, "players": { "online": 31234, "max": 200000 }, "icon": "data:image/png;base64,AA", "motd": {} });
        let p = super::parse(&on).unwrap();
        assert_eq!(p["players"]["online"], 31234.0);
        assert_eq!(p["icon"], "data:image/png;base64,AA");
        assert_eq!(
            super::parse(&json!({ "online": false, "ip": "1.2.3.4" })).unwrap(),
            json!({ "online": false })
        );
        assert!(super::parse(&json!({ "online": true })).is_err());
    }

    #[test]
    fn builds_urls_and_checks_domains() {
        assert_eq!(
            super::status_url("hypixel.net", false),
            "https://api.mcsrvstat.us/3/hypixel.net"
        );
        assert_eq!(
            super::status_url("a.b", true),
            "https://api.mcsrvstat.us/bedrock/3/a.b"
        );
        assert!(super::valid_domain("mc.example.com:25565"));
        assert!(!super::valid_domain("x/../y"));
    }

    #[test]
    fn builds_mcapi_urls() {
        assert_eq!(
            super::mcapi_status_url("play.example.com:19132", true),
            "https://mcapi.tr/api/v1/status/play.example.com%3A19132?bedrock=true"
        );
        assert_eq!(
            super::mcapi_history_url("play.example.com", false),
            "https://mcapi.tr/api/v1/history/play.example.com?period=24h&bedrock=false"
        );
    }

    /// Homarr's "maps an online MCAPI.TR server" case, and the offline 404 body.
    #[test]
    fn parses_mcapi_status() {
        let online = json!({
            "online": true,
            "players": { "online": 12, "max": 100, "sample": [] },
            "favicon": "data:image/png;base64,AAAA",
            "version": { "name": "Paper 1.21", "protocol": 767 },
            "motd": { "clean_lines": ["   Welcome", ""] },
            "roundTripLatency": 31
        });
        assert_eq!(
            super::parse_mcapi_status(&online).unwrap(),
            json!({
                "online": true,
                "players": { "online": 12.0, "max": 100.0 },
                "icon": "data:image/png;base64,AAAA",
                "version": "Paper 1.21",
                "motd": ["Welcome"],
                "latencyMs": 31.0
            })
        );
        assert_eq!(
            super::parse_mcapi_status(&json!({ "online": false, "error": "DNS_LOOKUP_FAILED" }))
                .unwrap(),
            json!({ "online": false })
        );
        // Stale observations, missing players and non-PNG icons.
        let sparse = super::parse_mcapi_status(&json!({
            "online": true, "players": null, "stale": true,
            "favicon": "https://example.com/icon.png", "version": { "name": null }, "roundTripLatency": null
        }))
        .unwrap();
        assert_eq!(sparse, json!({ "online": true, "stale": true }));
        assert!(super::parse_mcapi_status(&json!({ "error": "Too many requests" })).is_err());
    }

    #[test]
    fn parses_mcapi_history() {
        let v = json!({ "data": { "points": [
            { "timestamp": "2026-12-10T00:00:00.000Z", "average_players": 10.5 },
            { "timestamp": "2026-12-10T01:00:00.000Z", "average_players": null },
            { "timestamp": "2026-12-10T02:00:00.000Z", "average_players": 12 }
        ] } });
        assert_eq!(
            super::parse_mcapi_history(&v).unwrap(),
            vec![Some(10.5), None, Some(12.0)]
        );
        assert!(super::parse_mcapi_history(&json!({ "data": {} })).is_err());
        assert!(super::parse_mcapi_history(&Value::Null).is_err());
    }

    /// Homarr's hasDrawableHistory cases.
    #[test]
    fn finds_drawable_history() {
        let cases: [(&[Option<f64>], bool); 6] = [
            (&[], false),
            (&[Some(5.0)], false),
            (&[None, None], false),
            (&[Some(5.0), None, Some(7.0)], false),
            (&[Some(0.0), Some(0.0)], true),
            (&[None, Some(5.0), Some(7.0)], true),
        ];
        for (history, expected) in cases {
            assert_eq!(
                super::has_drawable_history(history),
                expected,
                "{history:?}"
            );
        }
    }
}
