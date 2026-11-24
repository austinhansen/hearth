//! Linkwarden: links, collections and tags.
//! Ported from Homarr's stats/providers/linkwarden.ts.

use std::collections::HashSet;

use reqwest::Method;
use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("linkwarden", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("linkwarden", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (collections, tags) = futures::try_join!(
        c.json::<Value>(c.authed(Method::GET, "/api/v1/collections")?),
        c.json::<Value>(c.authed(Method::GET, "/api/v1/tags")?),
    )?;
    let collections = collection_list(&collections)?;
    let mut page = tag_page(&tags)?;
    let mut tag_count = page.0;
    let mut seen = HashSet::new();
    while let Some(cursor) = page.1 {
        if !seen.insert(cursor.clone()) || seen.len() > 1000 {
            return Err(Error::Parse("tag pages repeat or never end".into()));
        }
        let next: Value = c
            .json(
                c.authed(Method::GET, "/api/v1/tags")?
                    .query(&[("cursor", cursor)]),
            )
            .await?;
        page = tag_page(&next)?;
        tag_count += page.0;
    }
    let links: f64 = collections
        .iter()
        .map(|c| c["_count"]["links"].as_f64().unwrap_or(0.0))
        .sum();
    Ok(vec![
        stat("Links", thousands(links)),
        stat("Collections", collections.len()),
        stat("Tags", tag_count),
    ])
}

/// Collections come as a list, `{ response }` or `{ data: { collections } }` depending on the version.
fn collection_list(v: &Value) -> R<&Vec<Value>> {
    v.as_array()
        .or_else(|| v["response"].as_array())
        .or_else(|| v["data"]["collections"].as_array())
        .ok_or_else(|| Error::Parse("no collections".into()))
}

/// The number of tags on this page and the cursor of the next one. The paginated v1 envelope
/// wins when a response also carries the legacy `response` field.
fn tag_page(v: &Value) -> R<(usize, Option<String>)> {
    if let Some(tags) = v["data"]["tags"].as_array() {
        let cursor = match &v["data"]["nextCursor"] {
            Value::Number(n) => Some(n.to_string()),
            Value::String(s) => Some(s.clone()),
            _ => None,
        };
        return Ok((tags.len(), cursor));
    }
    v["response"]
        .as_array()
        .or_else(|| v.as_array())
        .map(|t| (t.len(), None))
        .ok_or_else(|| Error::Parse("no tags".into()))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn reads_every_envelope() {
        let c =
            json!({ "response": [{ "_count": { "links": 10 } }, { "_count": { "links": 5 } }] });
        assert_eq!(super::collection_list(&c).unwrap().len(), 2);
        let c = json!({ "data": { "collections": [{ "_count": { "links": 1 } }] } });
        assert_eq!(super::collection_list(&c).unwrap().len(), 1);

        let t = json!({ "response": [{}, {}], "data": { "tags": [{}, {}, {}], "nextCursor": 42 } });
        assert_eq!(super::tag_page(&t).unwrap(), (3, Some("42".into())));
        assert_eq!(super::tag_page(&json!([{}])).unwrap(), (1, None));
        assert_eq!(
            super::tag_page(&json!({ "response": [] })).unwrap(),
            (0, None)
        );
    }
}
