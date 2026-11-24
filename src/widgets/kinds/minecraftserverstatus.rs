//! The "minecraftServerStatus" widget: whether a Minecraft server is up and how many players
//! are on it, from the public mcsrvstat.us API (as Homarr does).

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{self, Error};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("minecraftServerStatus", "Minecraft server status", "server")
            .describe("Whether a Minecraft server is online, and how many players are on it.")
            .size(1, 1)
            .refresh(300)
            .opt(Opt::text("title", "Title", "").help("Shown instead of the server address."))
            .opt(Opt::text("domain", "Server address", "hypixel.net"))
            .opt(Opt::switch("isBedrockServer", "Bedrock server", false)),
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

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let domain = c.opt_str("domain").trim().to_lowercase();
    if !valid_domain(&domain) {
        return Err("Enter the server's address, like play.example.com or 10.0.0.5:25565.".into());
    }
    let bedrock = c.opt_bool("isBedrockServer");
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

#[cfg(test)]
mod tests {
    use serde_json::json;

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
}
