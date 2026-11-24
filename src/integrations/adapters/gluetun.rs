//! Gluetun: VPN status and public address from the control server.
//! Ported from Homarr's gluetun/gluetun-integration.ts and gluetun-types.ts.
//!
//! The control server takes an API key (`X-API-Key`), basic auth, or nothing, as configured.

use reqwest::Method;
use serde_json::{Value, json};

use super::util::opt_text;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("gluetun", |c| Box::pin(test(c)));
    r.vpn.insert("gluetun", |c| Box::pin(summary(c)));
    r.stats.insert("gluetun", |c| Box::pin(stats(c)));
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(c.authed(Method::GET, path)?).await
}

async fn test(c: Ctx) -> R<()> {
    c.ok(c.authed(Method::GET, "/v1/vpn/status")?).await
}

/// A `VpnSummary`: `{ vpnStatus, publicIp, country?, city? }`.
async fn summary(c: Ctx) -> R<Value> {
    let (status, ip) = tokio::try_join!(get(&c, "/v1/vpn/status"), get(&c, "/v1/publicip/ip"))?;
    map_summary(&status, &ip)
}

const STATUSES: &[&str] = &["running", "stopped", "starting", "stopping", "crashed"];

fn map_summary(status: &Value, ip: &Value) -> R<Value> {
    let s = status["status"]
        .as_str()
        .filter(|s| STATUSES.contains(s))
        .ok_or_else(|| Error::Parse("unknown VPN status".into()))?;
    let public_ip = ip["public_ip"]
        .as_str()
        .ok_or_else(|| Error::Parse("no public address".into()))?;
    let mut out = json!({ "vpnStatus": s, "publicIp": public_ip });
    for (from, to) in [("country", "country"), ("city", "city")] {
        if let Some(v) = opt_text(&ip[from]) {
            out[to] = json!(v);
        }
    }
    Ok(out)
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let s = summary(c).await?;
    let text = |k: &str| {
        s[k].as_str()
            .filter(|v| !v.is_empty())
            .unwrap_or("–")
            .to_string()
    };
    Ok(vec![
        stat("VPN status", text("vpnStatus")),
        stat("Public IP", text("publicIp")),
        stat("Country", text("country")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_status_and_address() {
        let ip = json!({ "public_ip": "203.0.113.7", "region": "Noord-Holland", "country": "Netherlands", "city": "Amsterdam",
                         "organization": "Example VPN", "timezone": "Europe/Amsterdam" });
        let s = map_summary(&json!({ "status": "running" }), &ip).unwrap();
        assert_eq!(
            s,
            json!({ "vpnStatus": "running", "publicIp": "203.0.113.7", "country": "Netherlands", "city": "Amsterdam" })
        );

        let s = map_summary(&json!({ "status": "stopped" }), &json!({ "public_ip": "" })).unwrap();
        assert_eq!(s, json!({ "vpnStatus": "stopped", "publicIp": "" }));

        assert!(map_summary(&json!({ "status": "weird" }), &ip).is_err());
    }
}
