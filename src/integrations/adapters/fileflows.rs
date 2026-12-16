//! FileFlows: queue and processing counts for the stats widget.
//! Ported from Homarr's stats/providers/fileflows.ts.
//!
//! With a Fenrus dashboard token (FileFlows: Config → General → Fenrus Dashboard Endpoint),
//! the counts come from `/webhook/fenrus`, which takes the token as `X-Webhook-Token`.
//! Without one, from the unauthenticated `/api/status`.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

const TOKEN: &str = "fenrusDashboardToken";

pub fn register(r: &mut Registry) {
    r.test.insert("fileflows", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("fileflows", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    if c.has_secret(TOKEN) {
        let req = c.authed(reqwest::Method::GET, "/webhook/fenrus")?;
        let v: Value = c.json(req).await?;
        return map(&fenrus_to_status(&v)?);
    }
    let v: Value = c.json(c.get("/api/status")).await?;
    map(&v)
}

/// The Fenrus dashboard's `{ Unprocessed, Processing, Processed }`, as `/api/status` names them.
fn fenrus_to_status(v: &Value) -> R<Value> {
    let n = |k: &str| {
        v[k].as_u64()
            .ok_or_else(|| Error::Parse(format!("no {k} count")))
    };
    Ok(serde_json::json!({
        "queue": n("Unprocessed")?,
        "processing": n("Processing")?,
        "processed": n("Processed")?,
        "time": null,
    }))
}

fn map(v: &Value) -> R<Vec<Stat>> {
    let n = |k: &str| {
        v[k].as_u64()
            .map(|n| thousands(n as f64))
            .ok_or_else(|| Error::Parse(format!("no {k} count")))
    };
    let mut out = vec![
        stat("Queued", n("queue")?),
        stat("Processing", n("processing")?),
        stat("Processed", n("processed")?),
    ];
    if let Some(t) = v["time"].as_str().filter(|t| !t.is_empty()) {
        out.push(stat("Processing time", t));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use serde_json::json;

    #[test]
    fn maps_status() {
        let s = map(&json!({ "queue": 12, "processing": 1, "processed": 4000, "time": "2h 3m" }))
            .unwrap();
        let vals: Vec<_> = s.iter().map(|s| s.value.as_str()).collect();
        assert_eq!(vals, ["12", "1", "4,000", "2h 3m"]);
        assert_eq!(
            map(&json!({ "queue": 0, "processing": 0, "processed": 0, "time": null }))
                .unwrap()
                .len(),
            3
        );
    }

    #[test]
    fn maps_fenrus_dashboard() {
        let status =
            fenrus_to_status(&json!({ "Unprocessed": 7, "Processing": 2, "Processed": 1500 }))
                .unwrap();
        let s = map(&status).unwrap();
        let vals: Vec<_> = s.iter().map(|s| s.value.as_str()).collect();
        assert_eq!(vals, ["7", "2", "1,500"]);
        assert!(
            fenrus_to_status(&json!({ "Unprocessed": -1, "Processing": 0, "Processed": 0 }))
                .is_err()
        );
        assert!(fenrus_to_status(&json!({ "queue": 1 })).is_err());
    }

    #[test]
    fn authenticates_with_the_fenrus_token_only_when_set() {
        let ctx = |secrets: &[(&str, &str)]| {
            Arc::new(Context {
                integ: Integration {
                    id: "i".into(),
                    name: "n".into(),
                    kind: "fileflows".into(),
                    url: "http://ff.lan:19200".into(),
                    external_url: String::new(),
                    secrets: secrets
                        .iter()
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .collect(),
                },
                client: reqwest::Client::new(),
            })
        };
        let req = ctx(&[(TOKEN, "tok")])
            .authed(reqwest::Method::GET, "/webhook/fenrus")
            .unwrap()
            .build()
            .unwrap();
        assert_eq!(req.headers()["X-Webhook-Token"], "tok");
        let req = ctx(&[])
            .authed(reqwest::Method::GET, "/api/status")
            .unwrap()
            .build()
            .unwrap();
        assert!(req.headers().get("X-Webhook-Token").is_none());
    }
}
