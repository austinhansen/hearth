//! Prometheus: scrape target health for the stats widget.
//! Ported from Homarr's stats/providers/prometheus.ts (optional basic auth).

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "prometheus",
        AdapterAuth::Static(HttpAuth::Modes(&[(
            &["username", "password"],
            HttpAuth::Basic {
                user: "username",
                fixed_user: "",
                pass: "password",
            },
        )])),
    );
    r.test.insert("prometheus", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("prometheus", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let mut req = c.get("/api/v1/targets");
    if c.has_secret("username") && c.has_secret("password") {
        req = req.basic_auth(c.secret("username")?, Some(c.secret("password")?));
    }
    let v: Value = c.json(req).await?;
    map(&v)
}

fn map(v: &Value) -> R<Vec<Stat>> {
    if v["status"] != "success" {
        return Err(Error::Parse("Prometheus didn't report success".into()));
    }
    let targets = v["data"]["activeTargets"]
        .as_array()
        .ok_or_else(|| Error::Parse("no active targets".into()))?;
    let health = |h: &str| targets.iter().filter(|t| t["health"] == h).count() as f64;
    Ok(vec![
        stat("Targets", thousands(targets.len() as f64)),
        stat("Up", thousands(health("up"))),
        stat("Down", thousands(health("down"))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_targets() {
        let v = serde_json::json!({ "status": "success", "data": {
            "activeTargets": [{ "health": "up" }, { "health": "up" }, { "health": "down" }, { "health": "unknown" }],
            "droppedTargets": []
        }});
        let s = map(&v).unwrap();
        let vals: Vec<_> = s.iter().map(|s| s.value.as_str()).collect();
        assert_eq!(vals, ["4", "2", "1"]);
        assert!(map(&serde_json::json!({ "status": "error" })).is_err());
    }
}
