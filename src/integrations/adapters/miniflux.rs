//! Miniflux: read and unread entry counts across feeds.
//! Ported from Homarr's stats/providers/miniflux.ts.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "miniflux",
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-Auth-Token",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("miniflux", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("miniflux", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c
        .json(
            c.get("/v1/feeds/counters")
                .header("X-Auth-Token", c.secret("apiKey")?),
        )
        .await?;
    map_stats(&v)
}

fn sum(v: &Value, key: &str) -> R<f64> {
    let map = v[key]
        .as_object()
        .ok_or_else(|| Error::Parse(format!("no {key}")))?;
    Ok(map.values().filter_map(Value::as_f64).sum())
}

fn map_stats(v: &Value) -> R<Vec<Stat>> {
    Ok(vec![
        stat("Read", thousands(sum(v, "reads")?)),
        stat("Unread", thousands(sum(v, "unreads")?)),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn sums_counters() {
        let v = json!({ "reads": { "1": 120, "2": 1000 }, "unreads": { "1": 4, "3": 9 } });
        let s = super::map_stats(&v).unwrap();
        assert_eq!(s[0].value, "1,120");
        assert_eq!(s[1].value, "13");
    }
}
