//! Caddy: reverse proxy upstream counts from the admin API, for the stats widget.
//! Ported from Homarr's stats/providers/caddy.ts.
//!
//! The admin API (port 2019 by default) has no authentication of its own.

use serde_json::Value;

use super::util::{expect_array, num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("caddy", AdapterAuth::Static(HttpAuth::None));
    r.test.insert("caddy", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("caddy", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c.json(c.get("/reverse_proxy/upstreams")).await?;
    map(v)
}

fn map(v: Value) -> R<Vec<Stat>> {
    let upstreams = expect_array(v, "upstreams")?;
    let requests: f64 = upstreams.iter().map(|u| num(&u["num_requests"])).sum();
    let fails: f64 = upstreams.iter().map(|u| num(&u["fails"])).sum();
    Ok(vec![
        stat("Upstreams", thousands(upstreams.len() as f64)),
        stat("Active requests", thousands(requests)),
        stat("Failed requests", thousands(fails)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sums_upstreams() {
        let v = json!([
            { "address": "10.0.0.2:8080", "num_requests": 3, "fails": 1 },
            { "address": "10.0.0.3:8080", "num_requests": 4, "fails": 0 }
        ]);
        let s = map(v).unwrap();
        assert_eq!(s[0].value, "2");
        assert_eq!(s[1].value, "7");
        assert_eq!(s[2].value, "1");
        assert!(map(json!({})).is_err());
    }
}
