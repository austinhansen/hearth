//! Healthchecks: check counts by status, for the stats widget.
//! Ported from Homarr's stats/providers/healthchecks.ts.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "healthchecks",
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-Api-Key",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("healthchecks", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("healthchecks", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c
        .json(
            c.get("/api/v3/checks/")
                .header("X-Api-Key", c.secret("apiKey")?),
        )
        .await?;
    map(&v)
}

fn map(v: &Value) -> R<Vec<Stat>> {
    let checks = v["checks"]
        .as_array()
        .ok_or_else(|| Error::Parse("expected a list of checks".into()))?;
    let count = |s: &str| thousands(checks.iter().filter(|c| c["status"] == s).count() as f64);
    Ok(vec![
        stat("Up checks", count("up")),
        stat("Down checks", count("down")),
        stat("Checks in grace", count("grace")),
        stat("New checks", count("new")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_statuses() {
        let v = json!({ "checks": [
            { "name": "backup", "status": "up" },
            { "name": "cron", "status": "up" },
            { "name": "db", "status": "down" },
            { "name": "x", "status": "grace" },
            { "name": "y", "status": "paused" }
        ]});
        let vals: Vec<_> = map(&v).unwrap().into_iter().map(|s| s.value).collect();
        assert_eq!(vals, ["2", "1", "1", "0"]);
    }
}
