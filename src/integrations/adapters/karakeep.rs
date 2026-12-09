//! Karakeep: bookmark statistics for the stats widget.
//! Ported from Homarr's stats/providers/karakeep.ts.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("karakeep", AdapterAuth::Static(HttpAuth::Bearer("apiKey")));
    r.test.insert("karakeep", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("karakeep", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c
        .json(
            c.get("/api/v1/users/me/stats")
                .bearer_auth(c.secret("apiKey")?),
        )
        .await?;
    map_stats(&v)
}

fn map_stats(v: &Value) -> R<Vec<Stat>> {
    let fields = [
        ("numBookmarks", "Bookmarks"),
        ("numFavorites", "Favorites"),
        ("numArchived", "Archived"),
        ("numHighlights", "Highlights"),
        ("numLists", "Lists"),
        ("numTags", "Tags"),
    ];
    fields
        .iter()
        .map(|(key, label)| {
            let n = v[*key]
                .as_f64()
                .filter(|n| *n >= 0.0)
                .ok_or_else(|| Error::Parse(format!("no {key}")))?;
            Ok(stat(*label, thousands(n)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn maps_user_stats() {
        let v = json!({ "numBookmarks": 2500, "numFavorites": 12, "numArchived": 300, "numHighlights": 4, "numLists": 6, "numTags": 81 });
        let s = super::map_stats(&v).unwrap();
        assert_eq!(s.len(), 6);
        assert_eq!(
            (s[0].label.as_str(), s[0].value.as_str()),
            ("Bookmarks", "2,500")
        );
        assert_eq!(s[5].value, "81");
    }
}
