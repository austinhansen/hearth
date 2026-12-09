//! Spoolman: active spools and the filament left on them.
//! Ported from Homarr's stats/providers/spoolman.ts. Spoolman has no authentication.

use serde_json::Value;

use super::util::{expect_array, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("spoolman", AdapterAuth::Static(HttpAuth::None));
    r.test.insert("spoolman", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("spoolman", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c.json(c.get("/api/v1/spool")).await?;
    map_stats(v)
}

fn map_stats(v: Value) -> R<Vec<Stat>> {
    let spools = expect_array(v, "spools")?;
    let active: Vec<&Value> = spools.iter().filter(|s| s["archived"] != true).collect();
    // One spool without a known weight makes the total unknown, as in Homarr.
    let remaining = active.iter().try_fold(0.0, |sum, s| {
        s["remaining_weight"].as_f64().map(|w| sum + w)
    });
    Ok(vec![
        stat("Spools", active.len()),
        stat(
            "Remaining weight",
            remaining.map_or_else(|| "–".to_string(), |g| format!("{} g", thousands(g))),
        ),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn skips_archived_spools() {
        let v = json!([
            { "id": 1, "remaining_weight": 750.4, "archived": false },
            { "id": 2, "remaining_weight": 1000, "archived": false },
            { "id": 3, "remaining_weight": 5, "archived": true }
        ]);
        let s = super::map_stats(v).unwrap();
        assert_eq!(s[0].value, "2");
        assert_eq!(s[1].value, "1,750 g");
    }

    #[test]
    fn unknown_weight_is_unknown_total() {
        let v = json!([{ "id": 1, "remaining_weight": null, "archived": false }, { "id": 2, "remaining_weight": 10, "archived": false }]);
        assert_eq!(super::map_stats(v).unwrap()[1].value, "–");
    }
}
