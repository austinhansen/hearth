//! Jellystat: plays per library type over the last 30 days. Ported from Homarr's
//! stats/providers/jellystat.ts; the test fetches the same numbers, as Homarr's does.

use serde_json::Value;

use super::util::{num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "jellystat",
        AdapterAuth::Static(HttpAuth::Header {
            name: "X-API-Token",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("jellystat", |c| {
        Box::pin(async move { fetch(&c).await.map(|_| ()) })
    });
    r.stats.insert("jellystat", |c| {
        Box::pin(async move { Ok(map(&fetch(&c).await?)) })
    });
}

async fn fetch(c: &Ctx) -> R<Value> {
    let v: Value = c
        .json(
            c.get("/stats/getViewsByLibraryType")
                .query(&[("days", "30")])
                .header("X-API-Token", c.secret("apiKey")?),
        )
        .await?;
    if ["Audio", "Movie", "Series", "Other"]
        .iter()
        .all(|k| v[k].is_number())
    {
        Ok(v)
    } else {
        Err(Error::Parse("expected play counts by library type".into()))
    }
}

fn map(v: &Value) -> Vec<Stat> {
    vec![
        stat("Song plays (30 days)", thousands(num(&v["Audio"]))),
        stat("Movie plays (30 days)", thousands(num(&v["Movie"]))),
        stat("Episode plays (30 days)", thousands(num(&v["Series"]))),
        stat("Other plays (30 days)", thousands(num(&v["Other"]))),
    ]
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn maps() {
        let s = map(&json!({ "Audio": 1520, "Movie": 4, "Series": 33, "Other": 0 }));
        assert_eq!(s[0].value, "1,520");
        assert_eq!(s[2].label, "Episode plays (30 days)");
    }
}
