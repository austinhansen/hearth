//! Stash: library counts and sizes through its GraphQL API. Ported from Homarr's
//! stats/providers/stash.ts; the test fetches the same numbers, as Homarr's does.

use serde_json::{Value, json};

use super::audiobookshelf::duration;
use super::util::{bytes, num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "stash",
        AdapterAuth::Static(HttpAuth::Header {
            name: "ApiKey",
            prefix: "",
            secret: "apiKey",
        }),
    );
    r.test.insert("stash", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("stash", |c| Box::pin(stats(c)));
}

const QUERY: &str = "query { stats { scene_count scenes_size scenes_duration image_count images_size gallery_count performer_count studio_count tag_count } }";

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let v: Value = c
        .json(
            c.post("/graphql")
                .header("ApiKey", c.secret("apiKey")?)
                .json(&json!({ "query": QUERY })),
        )
        .await?;
    map(&v)
}

fn map(v: &Value) -> R<Vec<Stat>> {
    if v["errors"].as_array().is_some_and(|e| !e.is_empty()) {
        let message = v["errors"][0]["message"]
            .as_str()
            .unwrap_or("GraphQL error");
        return Err(Error::Other(format!(
            "Stash answered with an error: {message}"
        )));
    }
    let s = &v["data"]["stats"];
    if !s["scene_count"].is_number() {
        return Err(Error::Parse("expected data.stats".into()));
    }
    Ok(vec![
        stat("Scenes", thousands(num(&s["scene_count"]))),
        stat("Scene size", bytes(num(&s["scenes_size"]))),
        stat("Scene duration", duration(num(&s["scenes_duration"]))),
        stat("Images", thousands(num(&s["image_count"]))),
        stat("Image size", bytes(num(&s["images_size"]))),
        stat("Galleries", thousands(num(&s["gallery_count"]))),
        stat("Performers", thousands(num(&s["performer_count"]))),
        stat("Studios", thousands(num(&s["studio_count"]))),
        stat("Tags", thousands(num(&s["tag_count"]))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps() {
        let v = json!({ "data": { "stats": {
            "scene_count": 10, "scenes_size": 1073741824.0, "scenes_duration": 5400.0, "image_count": 2000,
            "images_size": 0, "gallery_count": 1, "performer_count": 2, "studio_count": 3, "tag_count": 4
        }}});
        let s = map(&v).unwrap();
        assert_eq!(s[1].value, "1.0 GB");
        assert_eq!(s[2].value, "1h 30m");
        assert_eq!(s[3].value, "2,000");
        assert!(map(&json!({ "errors": [{ "message": "nope" }] })).is_err());
    }
}
