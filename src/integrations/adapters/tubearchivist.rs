//! Tube Archivist: pending downloads, videos, channels and playlists. Ported from Homarr's
//! stats/providers/tubearchivist.ts; the test fetches the same numbers, as Homarr's does.

use serde_json::Value;

use super::util::{num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "tubearchivist",
        AdapterAuth::Static(HttpAuth::Header {
            name: "Authorization",
            prefix: "Token ",
            secret: "apiKey",
        }),
    );
    r.test.insert("tubearchivist", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("tubearchivist", |c| Box::pin(stats(c)));
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(
        c.get(path)
            .header("Authorization", format!("Token {}", c.secret("apiKey")?)),
    )
    .await
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (downloads, videos, channels, playlists) = tokio::try_join!(
        get(&c, "/api/stats/download/"),
        get(&c, "/api/stats/video/"),
        get(&c, "/api/stats/channel/"),
        get(&c, "/api/stats/playlist/"),
    )?;
    map(&downloads, &videos, &channels, &playlists)
}

fn map(downloads: &Value, videos: &Value, channels: &Value, playlists: &Value) -> R<Vec<Stat>> {
    for v in [videos, channels, playlists] {
        if !v["doc_count"].is_number() {
            return Err(Error::Parse("expected doc_count".into()));
        }
    }
    Ok(vec![
        // "pending" is null when nothing is queued.
        stat("Pending downloads", thousands(num(&downloads["pending"]))),
        stat("Videos", thousands(num(&videos["doc_count"]))),
        stat("Channels", thousands(num(&channels["doc_count"]))),
        stat("Playlists", thousands(num(&playlists["doc_count"]))),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn maps() {
        let s = map(
            &json!({ "pending": null }),
            &json!({ "doc_count": 1203 }),
            &json!({ "doc_count": 4 }),
            &json!({ "doc_count": 0 }),
        )
        .unwrap();
        assert_eq!(s[0].value, "0");
        assert_eq!(s[1].value, "1,203");
    }
}
