//! Gatus: endpoint health counts, for the stats widget.
//! Ported from Homarr's stats/providers/gatus.ts.
//!
//! An endpoint is up or down by its latest result; endpoints without results are unknown.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("gatus", AdapterAuth::Static(HttpAuth::None));
    r.test.insert("gatus", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("gatus", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c.json(c.get("/api/v1/endpoints/statuses")).await?;
    map(&v)
}

fn map(v: &Value) -> R<Vec<Stat>> {
    // Gatus answers a list; Homarr also accepts endpoints keyed by name.
    let endpoints: Vec<&Value> = match v {
        Value::Array(a) => a.iter().collect(),
        Value::Object(o) => o.values().collect(),
        _ => return Err(Error::Parse("expected a list of endpoints".into())),
    };
    let last = |e: &Value| {
        e["results"]
            .as_array()
            .and_then(|r| r.last())
            .and_then(|r| r["success"].as_bool())
    };
    let up = endpoints.iter().filter(|e| last(e) == Some(true)).count();
    let down = endpoints.iter().filter(|e| last(e) == Some(false)).count();
    let total = endpoints.len();
    Ok(vec![
        stat("Up", thousands(up as f64)),
        stat("Down", thousands(down as f64)),
        stat("Unknown", thousands((total - up - down) as f64)),
        stat("Total", thousands(total as f64)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_by_latest_result() {
        let v = json!([
            { "name": "a", "results": [{ "success": false }, { "success": true }] },
            { "name": "b", "results": [{ "success": false }] },
            { "name": "c", "results": [] }
        ]);
        let vals: Vec<_> = map(&v).unwrap().into_iter().map(|s| s.value).collect();
        assert_eq!(vals, ["1", "1", "1", "3"]);
        let keyed = json!({ "x": { "results": [{ "success": true }] } });
        assert_eq!(map(&keyed).unwrap()[0].value, "1");
    }
}
