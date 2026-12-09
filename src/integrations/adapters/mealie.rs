//! Mealie: household statistics for the stats widget.
//! Ported from Homarr's stats/providers/mealie.ts.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("mealie", AdapterAuth::Static(HttpAuth::Bearer("apiKey")));
    r.test.insert("mealie", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("mealie", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c
        .json(
            c.get("/api/households/statistics")
                .bearer_auth(c.secret("apiKey")?),
        )
        .await?;
    map_stats(&v)
}

fn count(v: &Value, key: &str) -> R<f64> {
    v[key]
        .as_f64()
        .filter(|n| *n >= 0.0)
        .ok_or_else(|| Error::Parse(format!("no {key}")))
}

fn map_stats(v: &Value) -> R<Vec<Stat>> {
    Ok(vec![
        stat("Recipes", thousands(count(v, "totalRecipes")?)),
        stat("Users", thousands(count(v, "totalUsers")?)),
        stat("Categories", thousands(count(v, "totalCategories")?)),
        stat("Tags", thousands(count(v, "totalTags")?)),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn maps_household_statistics() {
        let v = json!({ "totalRecipes": 1204, "totalUsers": 3, "totalCategories": 12, "totalTags": 40, "totalTools": 2 });
        let s = super::map_stats(&v).unwrap();
        assert_eq!(s[0].label, "Recipes");
        assert_eq!(s[0].value, "1,204");
        assert_eq!(s[3].value, "40");
        assert!(super::map_stats(&json!({ "totalRecipes": 1 })).is_err());
    }
}
