//! Tandoor: users and recipes in the first space, and the keyword count.
//! Ported from Homarr's stats/providers/tandoor.ts.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("tandoor", AdapterAuth::Static(HttpAuth::Bearer("apiKey")));
    r.test.insert("tandoor", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("tandoor", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let key = c.secret("apiKey")?;
    let (spaces, keywords) = futures::try_join!(
        c.json::<Value>(c.get("/api/space/").bearer_auth(key)),
        c.json::<Value>(
            c.get("/api/keyword/")
                .query(&[("page", "1"), ("page_size", "1")])
                .bearer_auth(key)
        ),
    )?;
    map_stats(&spaces, &keywords)
}

fn map_stats(spaces: &Value, keywords: &Value) -> R<Vec<Stat>> {
    // Older versions answer a plain list, newer ones a paginated `{ results }`.
    let list = spaces
        .as_array()
        .or_else(|| spaces["results"].as_array())
        .ok_or_else(|| Error::Parse("no spaces".into()))?;
    let first = list.first();
    let field = |k: &str| {
        first
            .and_then(|s| s[k].as_f64())
            .map(thousands)
            .unwrap_or_else(|| "–".into())
    };
    let keywords = keywords["count"]
        .as_f64()
        .ok_or_else(|| Error::Parse("no keyword count".into()))?;
    Ok(vec![
        stat("Users in first space", field("user_count")),
        stat("Recipes in first space", field("recipe_count")),
        stat("Keywords", thousands(keywords)),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn maps_both_space_shapes() {
        let kw = json!({ "count": 87, "results": [] });
        let a = super::map_stats(&json!([{ "user_count": 2, "recipe_count": 310 }]), &kw).unwrap();
        let b = super::map_stats(
            &json!({ "results": [{ "user_count": 2, "recipe_count": 310 }] }),
            &kw,
        )
        .unwrap();
        assert_eq!(a[1].value, "310");
        assert_eq!(b[0].value, "2");
        assert_eq!(a[2].value, "87");
        let empty = super::map_stats(&json!([]), &kw).unwrap();
        assert_eq!(empty[0].value, "–");
    }
}
