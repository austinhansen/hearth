//! FreshRSS: the total unread count for the stats widget.
//! Ported from Homarr's stats/providers/freshrss.ts.
//!
//! Signs in through the Google Reader API's ClientLogin, which answers in plain text
//! (`SID=…\nLSID=…\nAuth=…`), and sends the `Auth` token as `GoogleLogin auth=…`. The total
//! comes from the reading list, because feed and category counts overlap.

use serde_json::Value;

use super::util::thousands;
use crate::integrations::*;

const READING_LIST: &str = "user/-/state/com.google/reading-list";
const LOGIN_FAILED: &str = "FreshRSS authentication failed. Check the username and the API password set in FreshRSS's profile.";

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("freshrss", AdapterAuth::Dynamic(http_auth));
    r.test.insert("freshrss", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("freshrss", |c| Box::pin(stats(c)));
}

/// The token from ClientLogin's `Auth=` line.
fn parse_client_login(body: &str) -> R<String> {
    body.lines()
        .find_map(|l| l.strip_prefix("Auth="))
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.len() <= 512 && !t.contains(char::is_whitespace))
        .map(str::to_string)
        .ok_or_else(|| Error::Other(LOGIN_FAILED.into()))
}

async fn login(c: &Ctx) -> R<String> {
    let req = c.post("/api/greader.php/accounts/ClientLogin").form(&[
        ("Email", c.secret("username")?),
        ("Passwd", c.secret("password")?),
    ]);
    // Connection and certificate errors stay as they are; a refusal is a failed login.
    let body = match c.text(req).await {
        Err(Error::Unauthorized | Error::NotFound | Error::Status(_)) => {
            return Err(Error::Other(LOGIN_FAILED.into()));
        }
        other => other?,
    };
    parse_client_login(&body)
}

fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        let token = login(&c).await?;
        Ok(req.header("Authorization", format!("GoogleLogin auth={token}")))
    })
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let token = login(&c).await?;
    let v: Value = c
        .json(
            c.get("/api/greader.php/reader/api/0/unread-count?output=json")
                .header("Authorization", format!("GoogleLogin auth={token}")),
        )
        .await?;
    Ok(vec![stat("Unread", thousands(unread(&v)? as f64))])
}

fn unread(v: &Value) -> R<u64> {
    let counts = v["unreadcounts"]
        .as_array()
        .ok_or_else(|| Error::Parse("no unreadcounts".into()))?;
    counts
        .iter()
        .find(|e| e["id"] == READING_LIST)
        .ok_or_else(|| Error::Parse("FreshRSS did not report a reading list unread count".into()))?
        ["count"]
        .as_u64()
        .ok_or_else(|| Error::Parse("unreadable reading list count".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_token_from_client_login() {
        assert_eq!(
            parse_client_login("SID=a\nLSID=null\nAuth=homarr/abc=def\n").unwrap(),
            "homarr/abc=def"
        );
        assert!(parse_client_login("Error=BadAuthentication\n").is_err());
        assert!(parse_client_login("Auth=\n").is_err());
        assert!(parse_client_login("Auth=has space\n").is_err());
    }

    #[test]
    fn uses_the_reading_list_instead_of_summing() {
        let v = json!({
            "max": 10,
            "unreadcounts": [
                { "id": "feed/1", "count": 10, "newestItemTimestampUsec": "0" },
                { "id": "user/-/label/Uncategorized", "count": 10, "newestItemTimestampUsec": "0" },
                { "id": "user/-/state/com.google/reading-list", "count": 10, "newestItemTimestampUsec": "0" }
            ]
        });
        assert_eq!(unread(&v).unwrap(), 10);
        assert!(unread(&json!({ "unreadcounts": [{ "id": "feed/1", "count": 3 }] })).is_err());
        assert!(unread(&json!({})).is_err());
    }
}
