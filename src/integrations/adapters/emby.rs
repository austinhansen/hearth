//! Emby: current sessions, recently added media, a connection test and library stats.
//! Ported from Homarr's emby/emby-integration.ts. Emby's API is Jellyfin's ancestor, so the
//! session mapping is shared with the Jellyfin adapter.

use serde_json::Value;

use super::jellyfin::{counts_stats, map_session, rating, release_type, strings};
use super::util::{date, expect_array, opt_text, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("emby", |c| Box::pin(test(c)));
    r.media_sessions
        .insert("emby", |c, q| Box::pin(sessions(c, q)));
    r.media_releases.insert("emby", |c| Box::pin(releases(c)));
    r.stats.insert("emby", |c| Box::pin(stats(c)));
}

const DEVICE_ID: &str = "hearth-emby-integration";
const AUTHORIZATION: &str = r#"Emby Client="Dashboard", Device="Hearth", DeviceId="hearth-emby-integration", Version="0.1.0""#;

async fn get(c: &Ctx, path: &str) -> R<Value> {
    c.json(
        c.get(path)
            .header("X-Emby-Token", c.secret("apiKey")?)
            .header("Authorization", AUTHORIZATION),
    )
    .await
}

async fn test(c: Ctx) -> R<()> {
    // Homarr pings; System/Info also checks the API key.
    get(&c, "/emby/System/Info").await.map(|_| ())
}

async fn sessions(c: Ctx, q: CurrentSessionsInput) -> R<Vec<StreamSession>> {
    let v = get(&c, "/emby/Sessions").await?;
    Ok(expect_array(v, "sessions")?
        .iter()
        .filter_map(|s| {
            map_session(s, DEVICE_ID, q.show_only_playing, |id| {
                c.external_url(&format!("/Users/{id}/Images/Primary"))
            })
        })
        .collect())
}

fn map_release(c: &Ctx, item: &Value) -> Option<MediaRelease> {
    let id = item["Id"].as_str()?;
    Some(MediaRelease {
        id: id.into(),
        kind: release_type(item["Type"].as_str().unwrap_or("")).into(),
        title: text(&item["Name"]),
        subtitle: item["Taglines"][0].as_str().map(str::to_string),
        description: opt_text(&item["Overview"]),
        release_date: date(&item["PremiereDate"]).or_else(|| date(&item["DateCreated"])),
        poster: Some(c.external_url(&format!(
            "/Items/{id}/Images/Primary?maxHeight=492&maxWidth=328&quality=90"
        ))),
        backdrop: Some(c.external_url(&format!(
            "/Items/{id}/Images/Backdrop/0?maxWidth=960&quality=70"
        ))),
        producer: opt_text(&item["Studios"][0]["Name"]),
        rating: rating(&item["CommunityRating"]),
        tags: strings(&item["Genres"]),
        href: c.external_url(&format!(
            "/web/index.html#!/item?id={id}&serverId={}",
            text(&item["ServerId"])
        )),
        length: None,
    })
}

async fn releases(c: Ctx) -> R<Vec<MediaRelease>> {
    let users = get(&c, "/Users/Public").await?;
    let user = users[0]["Id"]
        .as_str()
        .ok_or_else(|| Error::Other("Emby has no users.".into()))?
        .to_string();
    let path = format!(
        "/Users/{user}/Items/Latest?Limit=100&Fields=CommunityRating,Studios,PremiereDate,Genres,ChildCount,ProductionYear,DateCreated,Overview,Taglines"
    );
    let items = expect_array(get(&c, &path).await?, "items")?;
    Ok(items.iter().filter_map(|i| map_release(&c, i)).collect())
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let (counts, sessions) =
        tokio::try_join!(get(&c, "/emby/Items/Counts"), get(&c, "/emby/Sessions"))?;
    Ok(counts_stats(&counts, &sessions, DEVICE_ID))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::jellyfin::tests::ctx;
    use super::*;

    #[test]
    fn maps_releases() {
        let c = ctx("emby", "http://emby:8096");
        let r = map_release(
            &c,
            &json!({
                "Id": "42", "ServerId": "srv", "Name": "Film", "Taglines": ["Big"], "Genres": ["Action"],
                "DateCreated": "2024-03-01T10:00:00.0000000Z", "Type": "Movie", "CommunityRating": 6.0
            }),
        )
        .unwrap();
        assert_eq!(r.kind, "movie");
        assert_eq!(r.subtitle.as_deref(), Some("Big"));
        assert_eq!(r.rating.as_deref(), Some("6.0"));
        assert_eq!(
            r.href,
            "http://emby:8096/web/index.html#!/item?id=42&serverId=srv"
        );
        assert!(r.release_date.is_some());
    }

    #[test]
    fn skips_own_session() {
        let s = json!({ "Id": "1", "UserId": "u", "DeviceId": DEVICE_ID });
        assert!(map_session(&s, DEVICE_ID, false, |_| String::new()).is_none());
    }
}
