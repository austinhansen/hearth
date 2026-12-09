//! NetAlertX: device totals, for the stats widget.
//! Ported from Homarr's stats/providers/netalertx.ts.
//!
//! `/devices/totals` answers a list of counts: total, connected, favourites, new, down.

use serde_json::Value;

use super::util::{num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("netalertx", AdapterAuth::Static(HttpAuth::Bearer("apiKey")));
    r.test.insert("netalertx", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("netalertx", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c
        .json(c.get("/devices/totals").bearer_auth(c.secret("apiKey")?))
        .await?;
    map(&v)
}

fn map(v: &Value) -> R<Vec<Stat>> {
    let t = v
        .as_array()
        .filter(|a| a.len() >= 5)
        .ok_or_else(|| Error::Parse("expected five device totals".into()))?;
    Ok(vec![
        stat("Total devices", thousands(num(&t[0]))),
        stat("Connected devices", thousands(num(&t[1]))),
        stat("New devices", thousands(num(&t[3]))),
        stat("Down alerts", thousands(num(&t[4]))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn picks_totals() {
        let vals: Vec<_> = map(&json!([42, "30", 5, 2, 1, 0]))
            .unwrap()
            .into_iter()
            .map(|s| s.value)
            .collect();
        assert_eq!(vals, ["42", "30", "2", "1"]);
        assert!(map(&json!([1, 2])).is_err());
    }
}
