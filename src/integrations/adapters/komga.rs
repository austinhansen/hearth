//! Komga: libraries, series and books. Ported from Homarr's stats/providers/komga.ts; the
//! test fetches the same numbers, as Homarr's does.

use reqwest::Method;
use serde_json::Value;

use super::util::{expect_array, num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("komga", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("komga", |c| Box::pin(stats(c)));
}

async fn call(c: &Ctx, method: Method, path: &str) -> R<Value> {
    let mut req = c
        .authed(method.clone(), path)?
        .header("Accept", "application/json");
    if method == Method::POST {
        req = req.header("Content-Type", "application/json").body("{}");
    }
    c.json(req).await
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (libraries, series, books) = tokio::try_join!(
        call(&c, Method::GET, "/api/v1/libraries"),
        call(&c, Method::POST, "/api/v1/series/list"),
        call(&c, Method::POST, "/api/v1/books/list"),
    )?;
    map(libraries, &series, &books)
}

fn map(libraries: Value, series: &Value, books: &Value) -> R<Vec<Stat>> {
    let available = expect_array(libraries, "libraries")?
        .iter()
        .filter(|l| l["unavailable"] != true)
        .count();
    for page in [series, books] {
        if !page["totalElements"].is_number() {
            return Err(Error::Parse("expected a page with totalElements".into()));
        }
    }
    Ok(vec![
        stat("Libraries", available),
        stat("Series", thousands(num(&series["totalElements"]))),
        stat("Books", thousands(num(&books["totalElements"]))),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn maps() {
        let s = map(
            json!([{ "id": "a" }, { "id": "b", "unavailable": true }]),
            &json!({ "totalElements": 12 }),
            &json!({ "totalElements": 3400 }),
        )
        .unwrap();
        assert_eq!(s[0].value, "1");
        assert_eq!(s[2].value, "3,400");
        assert!(map(json!([]), &json!({}), &json!({ "totalElements": 1 })).is_err());
    }
}
