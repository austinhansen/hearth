//! Changedetection.io: watches and unviewed changes, for the stats widget.
//! Ported from Homarr's stats/providers/changedetection.ts.

use serde_json::Value;

use super::util::{num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "changedetection",
        AdapterAuth::Static(HttpAuth::Header {
            name: "x-api-key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("changedetection", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("changedetection", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c
        .json(
            c.get("/api/v1/watch")
                .header("x-api-key", c.secret("apiKey")?),
        )
        .await?;
    map(&v)
}

fn map(v: &Value) -> R<Vec<Stat>> {
    let watches = v
        .as_object()
        .ok_or_else(|| Error::Parse("expected watches by id".into()))?;
    let diffs = watches
        .values()
        .filter(|w| num(&w["last_changed"]) > 0.0 && w["viewed"] == false)
        .count();
    Ok(vec![
        stat("Diffs detected", thousands(diffs as f64)),
        stat("Total observed", thousands(watches.len() as f64)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_unviewed_changes() {
        let v = json!({
            "a1": { "url": "https://a", "last_changed": 1700000000, "viewed": false },
            "b2": { "url": "https://b", "last_changed": 1700000000, "viewed": true },
            "c3": { "url": "https://c", "last_changed": 0, "viewed": false }
        });
        let s = map(&v).unwrap();
        assert_eq!((s[0].value.as_str(), s[1].value.as_str()), ("1", "3"));
    }
}
