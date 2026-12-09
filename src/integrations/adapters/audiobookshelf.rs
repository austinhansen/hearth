//! Audiobookshelf: library and listening stats for the "audioStats" widget, a connection test
//! and headline stats. Ported from Homarr's audiobookshelf/audiobookshelf-integration.ts.
//!
//! `extra` "audioStats" returns Homarr's AudiobookshelfDashboardData: `{ libraryCount,
//! totalAudiobooks, totalPodcasts, totalListeningTimeSeconds, activeSessions, libraries }`.

use futures::future::try_join_all;
use serde_json::{Value, json};

use super::util::{expect_array, num, text, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth.insert(
        "audiobookshelf",
        AdapterAuth::Static(HttpAuth::Bearer("apiKey")),
    );
    r.test.insert("audiobookshelf", |c| Box::pin(test(c)));
    r.extra.insert(("audiobookshelf", "audioStats"), |c, _| {
        Box::pin(dashboard(c))
    });
    r.stats.insert("audiobookshelf", |c| Box::pin(stats(c)));
}

fn authed(c: &Ctx, req: reqwest::RequestBuilder) -> R<reqwest::RequestBuilder> {
    Ok(req
        .bearer_auth(c.secret("apiKey")?)
        .header("Accept", "application/json"))
}

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(authed(c, c.get(path))?).await
}

async fn test(c: Ctx) -> R<()> {
    c.ok(c.get("/healthcheck")).await?;
    c.ok(authed(&c, c.post("/api/authorize"))?).await
}

/// A short length of time from seconds ("3d 4h", "2h 5m", "12m").
pub fn duration(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    let (d, h, m) = (s / 86_400, s % 86_400 / 3600, s % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

/// Combine the libraries (with each one's stats), listening stats and online users.
fn build(libraries: &[(Value, Value)], listening: &Value, online: &Value) -> Value {
    let (mut books, mut podcasts) = (0.0, 0.0);
    for (lib, stats) in libraries {
        match lib["mediaType"].as_str() {
            Some("book") => books += num(&stats["totalItems"]),
            Some("podcast") => podcasts += num(&stats["totalItems"]),
            _ => {}
        }
    }
    json!({
        "libraryCount": libraries.len(),
        "totalAudiobooks": books,
        "totalPodcasts": podcasts,
        "totalListeningTimeSeconds": num(&listening["totalTime"]),
        "activeSessions": online["openSessions"].as_array().map_or(0, Vec::len),
        "libraries": libraries.iter().map(|(lib, stats)| json!({
            "id": text(&lib["id"]),
            "name": text(&lib["name"]),
            "mediaType": text(&lib["mediaType"]),
            "totalItems": num(&stats["totalItems"]),
            "totalDurationSeconds": stats["totalDuration"].as_f64(),
            "totalSizeBytes": stats["totalSize"].as_f64(),
        })).collect::<Vec<_>>(),
    })
}

async fn dashboard(c: Ctx) -> R<Value> {
    let libraries = async {
        let v = get(&c, "/api/libraries").await?;
        let libs = expect_array(v["libraries"].clone(), "libraries")?;
        let paths: Vec<String> = libs
            .iter()
            .map(|l| format!("/api/libraries/{}/stats", text(&l["id"])))
            .collect();
        let stats = try_join_all(paths.iter().map(|p| get(&c, p))).await?;
        Ok::<_, Error>(libs.into_iter().zip(stats).collect::<Vec<_>>())
    };
    let (libraries, listening, online) = tokio::try_join!(
        libraries,
        get(&c, "/api/me/listening-stats"),
        get(&c, "/api/users/online")
    )?;
    Ok(build(&libraries, &listening, &online))
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let d = dashboard(c).await?;
    Ok(vec![
        stat("Audiobooks", thousands(num(&d["totalAudiobooks"]))),
        stat("Podcasts", thousands(num(&d["totalPodcasts"]))),
        stat(
            "Listening time",
            duration(num(&d["totalListeningTimeSeconds"])),
        ),
        stat("Sessions", thousands(num(&d["activeSessions"]))),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_dashboard() {
        let libs = vec![
            (
                json!({ "id": "l1", "name": "Books", "mediaType": "book" }),
                json!({ "totalItems": 12, "totalDuration": 3600.5, "totalSize": 1000 }),
            ),
            (
                json!({ "id": "l2", "name": "Pods", "mediaType": "podcast" }),
                json!({ "totalItems": 3 }),
            ),
        ];
        let d = build(
            &libs,
            &json!({ "totalTime": 7200 }),
            &json!({ "usersOnline": [], "openSessions": [{}, {}] }),
        );
        assert_eq!(d["libraryCount"], 2);
        assert_eq!(d["totalAudiobooks"], 12.0);
        assert_eq!(d["totalPodcasts"], 3.0);
        assert_eq!(d["activeSessions"], 2);
        assert_eq!(d["libraries"][1]["totalSizeBytes"], Value::Null);
        assert_eq!(duration(7200.0), "2h 0m");
        assert_eq!(duration(90_000.0), "1d 1h");
    }
}
