//! Nextcloud: CalDAV calendar events and notifications.
//! Ported from Homarr's nextcloud/nextcloud.integration.ts and nextcloud-url.ts. Homarr uses
//! tsdav and ical.js; here the CalDAV discovery (principal, calendar home, calendars) and the
//! time-range REPORT are plain WebDAV requests, and the events go through the iCal reader.

use reqwest::{Method, Url};
use serde_json::Value;

use super::ical;
use super::util::{date, text};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("nextcloud", AdapterAuth::Dynamic(http_auth));
    r.test.insert("nextcloud", |c| Box::pin(test(c)));
    r.calendar
        .insert("nextcloud", |c, q| Box::pin(calendar(c, q)));
    r.notifications
        .insert("nextcloud", |c| Box::pin(notifications(c)));
    r.stats.insert("nextcloud", |c| Box::pin(stats(c)));
}

const LOGO: &str = "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/nextcloud.svg";

/// The DAV root for an installation, keeping any base path (`/nextcloud`).
pub fn calendar_server_url(integration_url: &str) -> String {
    let base = integration_url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .trim_end_matches('/');
    if base.ends_with("/remote.php/dav") {
        format!("{base}/")
    } else {
        format!("{base}/remote.php/dav/")
    }
}

fn dav(c: &Ctx, method: &str, url: &str, depth: &str, body: String) -> R<reqwest::RequestBuilder> {
    let m = Method::from_bytes(method.as_bytes()).map_err(|e| Error::Other(e.to_string()))?;
    Ok(c.client
        .request(m, url)
        .basic_auth(c.secret("username")?, Some(c.secret("password")?))
        .header("Depth", depth)
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(body))
}

fn join(base: &str, href: &str) -> R<String> {
    let base =
        Url::parse(base).map_err(|_| Error::Other("The address isn't a valid URL.".into()))?;
    Ok(base
        .join(href)
        .map_err(|e| Error::Parse(e.to_string()))?
        .to_string())
}

async fn principal(c: &Ctx) -> R<String> {
    let root = calendar_server_url(&c.integ.url);
    let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>"#;
    let xml = c.text(dav(c, "PROPFIND", &root, "0", body.into())?).await?;
    let href = elements(&xml, "current-user-principal")
        .first()
        .and_then(|p| elements(p, "href").first().map(|h| unescape_xml(h.trim())))
        .ok_or_else(|| Error::Parse("no current-user-principal in the DAV answer".into()))?;
    join(&root, &href)
}

async fn test(c: Ctx) -> R<()> {
    principal(&c).await.map(|_| ())
}

/// The calendars (absolute URLs) that hold events.
async fn calendars(c: &Ctx) -> R<Vec<String>> {
    let principal = principal(c).await?;
    let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><c:calendar-home-set/></d:prop></d:propfind>"#;
    let xml = c
        .text(dav(c, "PROPFIND", &principal, "0", body.into())?)
        .await?;
    let home = elements(&xml, "calendar-home-set")
        .first()
        .and_then(|p| elements(p, "href").first().map(|h| unescape_xml(h.trim())))
        .ok_or_else(|| Error::Parse("no calendar-home-set in the DAV answer".into()))?;
    let home = join(&principal, &home)?;
    let body = r#"<?xml version="1.0"?><d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:resourcetype/><d:displayname/><c:supported-calendar-component-set/></d:prop></d:propfind>"#;
    let xml = c.text(dav(c, "PROPFIND", &home, "1", body.into())?).await?;
    parse_calendar_list(&xml)
        .iter()
        .map(|h| join(&home, h))
        .collect()
}

/// Hrefs of calendar collections that accept VEVENTs.
fn parse_calendar_list(xml: &str) -> Vec<String> {
    elements(xml, "response")
        .into_iter()
        .filter_map(|resp| {
            let is_calendar = elements(resp, "resourcetype")
                .first()
                .is_some_and(|rt| has_element(rt, "calendar"));
            if !is_calendar {
                return None;
            }
            let comps = elements(resp, "supported-calendar-component-set");
            if let Some(set) = comps.first()
                && !set.contains("\"VEVENT\"")
                && !set.contains("'VEVENT'")
            {
                return None;
            }
            elements(resp, "href")
                .first()
                .map(|h| unescape_xml(h.trim()))
        })
        .collect()
}

/// (href, calendar data) for every object in a calendar-query REPORT answer.
fn parse_objects(xml: &str) -> Vec<(String, String)> {
    elements(xml, "response")
        .into_iter()
        .filter_map(|resp| {
            let href = unescape_xml(elements(resp, "href").first()?.trim());
            let data = elements(resp, "calendar-data")
                .first()
                .map(|d| unescape_xml(d))?;
            Some((href, data))
        })
        .collect()
}

async fn calendar(c: Ctx, q: CalendarQuery) -> R<Vec<CalendarEvent>> {
    let fmt = |d: chrono::DateTime<chrono::Utc>| d.format("%Y%m%dT%H%M%SZ").to_string();
    let body = format!(
        r#"<?xml version="1.0"?><c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data/></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"><c:time-range start="{}" end="{}"/></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>"#,
        fmt(q.start),
        fmt(q.end)
    );
    let cals = calendars(&c).await?;
    let answers = futures::future::try_join_all(cals.iter().map(|url| {
        let req = dav(&c, "REPORT", url, "1", body.clone());
        let c = c.clone();
        async move { c.text(req?).await }
    }))
    .await?;
    let mut out = Vec::new();
    for xml in answers {
        for (href, data) in parse_objects(&xml) {
            out.extend(map_object(&c, &href, &data, q.start, q.end));
        }
    }
    Ok(out)
}

fn map_object(
    c: &Ctx,
    href: &str,
    data: &str,
    start: chrono::DateTime<chrono::Utc>,
    end: chrono::DateTime<chrono::Utc>,
) -> Vec<CalendarEvent> {
    let Some(cal) = ical::parse(data) else {
        return vec![];
    };
    let path = Url::parse("http://x/")
        .ok()
        .and_then(|b| b.join(href).ok())
        .map(|u| u.path().to_string())
        .unwrap_or_else(|| href.to_string());
    let slug = base64url(path.as_bytes());
    ical::occurrences(&cal, start, end)
        .into_iter()
        .map(|o| CalendarEvent {
            title: o.summary,
            description: o.description,
            start_date: o.start,
            end_date: Some(o.end),
            is_all_day: o.all_day,
            location: o.location,
            indicator_color: o.color.unwrap_or_else(|| "#ff8600".into()),
            links: vec![CalendarLink {
                name: "Nextcloud".into(),
                href: c.external_url(&format!(
                    "/apps/calendar/timeGridWeek/now/edit/sidebar/{slug}/{}",
                    o.start.timestamp()
                )),
                color: None,
                logo: Some(LOGO.into()),
            }],
            ..Default::default()
        })
        .collect()
}

async fn notifications(c: Ctx) -> R<Vec<Notification>> {
    let req = c
        .get("/ocs/v2.php/apps/notifications/api/v2/notifications")
        .query(&[("format", "json")])
        .basic_auth(c.secret("username")?, Some(c.secret("password")?))
        .header("OCS-APIRequest", "true");
    let v: Value = c.json(req).await?;
    map_notifications(&v)
}

fn map_notifications(v: &Value) -> R<Vec<Notification>> {
    let list = v["ocs"]["data"]
        .as_array()
        .ok_or_else(|| Error::Parse("expected ocs.data".into()))?;
    Ok(list
        .iter()
        .map(|n| Notification {
            id: text(&n["notification_id"]),
            revision: None,
            time: date(&n["datetime"]),
            title: text(&n["subject"]),
            body: text(&n["message"]),
            href: None,
        })
        .collect())
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    Ok(vec![stat(
        "Retrieved notifications",
        notifications(c).await?.len(),
    )])
}

// --- small XML helpers ---------------------------------------------------------------------

/// Inner text of every element whose local name (any namespace prefix) is `local`.
/// Enough for WebDAV multistatus answers; nested elements of the same name aren't expected.
pub fn elements<'a>(xml: &'a str, local: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(off) = xml[i..].find('<') {
        let at = i + off;
        let rest = &xml[at + 1..];
        let name_len = rest
            .find(|ch: char| ch.is_whitespace() || ch == '>' || ch == '/')
            .unwrap_or(rest.len());
        let qname = &rest[..name_len];
        i = at + 1;
        if qname.starts_with(['/', '?', '!']) || qname.rsplit(':').next() != Some(local) {
            continue;
        }
        let Some(close) = rest.find('>') else { break };
        if rest[..close].ends_with('/') {
            out.push("");
            i = at + 1 + close + 1;
            continue;
        }
        let content_start = at + 1 + close + 1;
        let end_tag = format!("</{qname}>");
        let Some(end) = xml[content_start..].find(&end_tag) else {
            break;
        };
        out.push(&xml[content_start..content_start + end]);
        i = content_start + end + end_tag.len();
    }
    out
}

fn has_element(xml: &str, local: &str) -> bool {
    !elements(xml, local).is_empty()
}

pub fn unescape_xml(s: &str) -> String {
    let s = s.trim();
    if let Some(inner) = s
        .strip_prefix("<![CDATA[")
        .and_then(|r| r.strip_suffix("]]>"))
    {
        return inner.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';').filter(|n| *n <= 10) else {
            out.push('&');
            rest = after;
            continue;
        };
        let ent = &after[..semi];
        let ch = match ent {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .or_else(|| ent.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match ch {
            Some(ch) => {
                out.push(ch);
                rest = &after[semi + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn base64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..=chunk.len() {
            out.push(A[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// Authenticate a Custom API request as this adapter does its own.
fn http_auth(c: Ctx, req: reqwest::RequestBuilder) -> BoxFut<reqwest::RequestBuilder> {
    Box::pin(async move {
        // OCS endpoints answer only requests that say they are API requests.
        Ok(req
            .basic_auth(c.secret("username")?, Some(c.secret("password")?))
            .header("OCS-APIRequest", "true"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dav_url_keeps_base_path() {
        assert_eq!(
            calendar_server_url("https://cloud.example.com"),
            "https://cloud.example.com/remote.php/dav/"
        );
        assert_eq!(
            calendar_server_url("https://example.com/nextcloud/"),
            "https://example.com/nextcloud/remote.php/dav/"
        );
        assert_eq!(
            calendar_server_url("https://example.com/nextcloud/remote.php/dav"),
            "https://example.com/nextcloud/remote.php/dav/"
        );
    }

    #[test]
    fn reads_calendar_list_and_objects() {
        let list = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:cal="urn:ietf:params:xml:ns:caldav">
 <d:response><d:href>/remote.php/dav/calendars/admin/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>
 <d:response><d:href>/remote.php/dav/calendars/admin/personal/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><cal:calendar/></d:resourcetype>
  <cal:supported-calendar-component-set><cal:comp name="VEVENT"/></cal:supported-calendar-component-set></d:prop></d:propstat></d:response>
 <d:response><d:href>/remote.php/dav/calendars/admin/tasks/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><cal:calendar/></d:resourcetype>
  <cal:supported-calendar-component-set><cal:comp name="VTODO"/></cal:supported-calendar-component-set></d:prop></d:propstat></d:response>
</d:multistatus>"#;
        assert_eq!(
            parse_calendar_list(list),
            vec!["/remote.php/dav/calendars/admin/personal/"]
        );

        let report = "<d:multistatus xmlns:d=\"DAV:\" xmlns:cal=\"urn:ietf:params:xml:ns:caldav\"><d:response><d:href>/remote.php/dav/calendars/admin/personal/abc.ics</d:href>\
<d:propstat><d:prop><d:getetag>&quot;1&quot;</d:getetag><cal:calendar-data>BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:abc\nDTSTART:20260105T100000Z\nDTEND:20260105T110000Z\nSUMMARY:Team &amp; tea\nCOLOR:#0082c9\nEND:VEVENT\nEND:VCALENDAR\n</cal:calendar-data></d:prop></d:propstat></d:response></d:multistatus>";
        let objs = parse_objects(report);
        assert_eq!(objs.len(), 1);
        assert_eq!(
            objs[0].0,
            "/remote.php/dav/calendars/admin/personal/abc.ics"
        );
        assert!(objs[0].1.contains("SUMMARY:Team & tea"));
    }

    #[test]
    fn maps_notifications() {
        let v = json!({ "ocs": { "meta": { "status": "ok" }, "data": [
            { "notification_id": 61, "app": "files_sharing", "datetime": "2026-11-20T10:15:00+00:00",
              "subject": "Alice shared a file with you", "message": "Report.pdf" }
        ] } });
        let n = map_notifications(&v).unwrap();
        assert_eq!(n[0].id, "61");
        assert_eq!(n[0].title, "Alice shared a file with you");
        assert_eq!(n[0].body, "Report.pdf");
        assert!(n[0].time.is_some());
    }

    #[test]
    fn helpers() {
        assert_eq!(
            base64url(b"/remote.php/dav/x.ics"),
            "L3JlbW90ZS5waHAvZGF2L3guaWNz"
        );
        assert_eq!(base64url(b"ab"), "YWI");
        assert_eq!(unescape_xml("a &lt;b&gt; &#65;&#x42;"), "a <b> AB");
    }
}
