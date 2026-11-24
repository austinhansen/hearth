//! Your Spotify: songs, listening time and artists over all time. Ported from Homarr's
//! stats/providers/your-spotify.ts; the test fetches the same numbers, as Homarr's does.
//! The API token goes in the `token` query parameter (the kind's declared HTTP auth).

use reqwest::Method;
use serde_json::Value;

use super::audiobookshelf::duration;
use super::util::{num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("yourSpotify", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("yourSpotify", |c| Box::pin(stats(c)));
}

const ALL_TIME_START: &str = "2006-04-23T00:00:00.000Z";

async fn get(c: &Ctx, endpoint: &str) -> R<Value> {
    let req = c
        .authed(Method::GET, &format!("/spotify/{endpoint}"))?
        .query(&[("start", ALL_TIME_START), ("timeSplit", "all")]);
    c.json(req).await
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (songs, time, artists) = tokio::try_join!(
        get(&c, "songs_per"),
        get(&c, "time_per"),
        get(&c, "different_artists_per")
    )?;
    map(&songs, &time, &artists)
}

fn map(songs: &Value, time: &Value, artists: &Value) -> R<Vec<Stat>> {
    if !(songs.is_array() && time.is_array() && artists.is_array()) {
        return Err(Error::Parse("expected lists of counts".into()));
    }
    let artists = artists[0]["artists"].as_array().map_or(0, Vec::len);
    Ok(vec![
        stat("Songs listened", thousands(num(&songs[0]["count"]))),
        stat("Listening time", duration(num(&time[0]["count"]) / 1000.0)),
        stat("Artists listened", thousands(artists as f64)),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn maps() {
        let s = map(
            &json!([{ "count": 12345, "_id": null }]),
            &json!([{ "count": 7_200_000 }]),
            &json!([{ "artists": ["a", "b"] }]),
        )
        .unwrap();
        assert_eq!(s[0].value, "12,345");
        assert_eq!(s[1].value, "2h 0m");
        assert_eq!(s[2].value, "2");
        let empty = map(&json!([]), &json!([]), &json!([])).unwrap();
        assert_eq!(empty[0].value, "0");
    }
}
