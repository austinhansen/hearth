//! Netdata: alarm counts for the stats widget.
//! Ported from Homarr's stats/providers/netdata.ts.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("netdata", AdapterAuth::Static(HttpAuth::None));
    r.test.insert("netdata", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("netdata", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c.json(c.get("/api/v1/info")).await?;
    map(&v)
}

fn count(v: &Value, what: &str) -> R<f64> {
    v.as_u64()
        .map(|n| n as f64)
        .ok_or_else(|| Error::Parse(format!("no {what} count")))
}

fn map(v: &Value) -> R<Vec<Stat>> {
    let alarms = &v["alarms"];
    Ok(vec![
        stat("Warnings", thousands(count(&alarms["warning"], "warning")?)),
        stat(
            "Criticals",
            thousands(count(&alarms["critical"], "critical")?),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_alarms() {
        let s = map(&serde_json::json!({ "version": "v2", "alarms": { "normal": 300, "warning": 2, "critical": 1 } })).unwrap();
        assert_eq!((s[0].value.as_str(), s[1].value.as_str()), ("2", "1"));
        assert!(map(&serde_json::json!({})).is_err());
    }
}
