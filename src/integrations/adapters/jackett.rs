//! Jackett: configured indexers, "test all" and stats, over the Torznab API (XML).
//! Ported from Homarr's jackett/jackett-integration.ts. Jackett's Torznab catalogue has no
//! health, so indexers' status is unknown until they're tested.

use futures::future::join_all;

use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("jackett", |c| Box::pin(test(c)));
    r.indexers.insert("jackett", |c| Box::pin(indexers(c)));
    r.indexers_test_all
        .insert("jackett", |c| Box::pin(test_all(c)));
    r.stats.insert("jackett", |c| Box::pin(stats(c)));
}

/// How many indexers to test at once.
const CONCURRENCY: usize = 4;

#[derive(Debug, PartialEq)]
struct JackettIndexer {
    id: String,
    title: String,
    link: String,
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

async fn torznab(c: &Ctx, id: &str, action: &str, extra: &[(&str, &str)]) -> R<String> {
    let path = format!("/api/v2.0/indexers/{}/results/torznab/api", encode(id));
    let req = c
        .get(&path)
        .query(&[("apikey", c.secret("apiKey")?), ("t", action)])
        .query(extra);
    c.text(req).await
}

// --- a little XML, enough for Torznab --------------------------------------------------------

fn unescape(s: &str) -> String {
    let s = s.trim();
    if let Some(inner) = s
        .strip_prefix("<![CDATA[")
        .and_then(|r| r.strip_suffix("]]>"))
    {
        return inner.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let entity = &rest[1..end];
        let ch = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16)
                .ok()
                .and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(ch) => {
                out.push(ch);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Where each `<name …>` element starts (not `<names>`), as (start, end of the open tag).
fn open_tags(xml: &str, name: &str) -> std::vec::IntoIter<(usize, usize)> {
    let pat = format!("<{name}");
    xml.match_indices(pat.as_str())
        .filter_map(|(i, _)| {
            let after = xml[i + pat.len()..].chars().next()?;
            if !(after.is_whitespace() || after == '>' || after == '/') {
                return None;
            }
            let end = xml[i..].find('>')? + i;
            Some((i, end))
        })
        .collect::<Vec<_>>()
        .into_iter()
}

fn attr(tag: &str, name: &str) -> Option<String> {
    for q in ['"', '\''] {
        let pat = format!(" {name}={q}");
        if let Some(i) = tag.find(&pat) {
            let rest = &tag[i + pat.len()..];
            return rest.find(q).map(|e| unescape(&rest[..e]));
        }
    }
    None
}

/// The text of the first `<name>…</name>` in `xml`.
fn child_text(xml: &str, name: &str) -> Option<String> {
    let (_, open_end) = open_tags(xml, name).next()?;
    if xml[..open_end].ends_with('/') {
        return Some(String::new());
    }
    let close = xml[open_end..].find(&format!("</{name}>"))? + open_end;
    Some(unescape(&xml[open_end + 1..close]))
}

/// A Torznab `<error code="…" description="…"/>` answer, as an error.
fn torznab_error(xml: &str) -> Option<Error> {
    let (s, e) = open_tags(xml, "error").next()?;
    let tag = &xml[s..e];
    let code = attr(tag, "code").unwrap_or_default();
    let description = attr(tag, "description").unwrap_or_else(|| "unknown error".into());
    // 100: incorrect API key; 101/102: account suspended / insufficient privileges.
    Some(if matches!(code.as_str(), "100" | "101" | "102") {
        Error::Unauthorized
    } else {
        Error::Other(format!("Jackett answered with an error: {description}"))
    })
}

fn parse_indexers(xml: &str) -> R<Vec<JackettIndexer>> {
    if let Some(e) = torznab_error(xml) {
        return Err(e);
    }
    if open_tags(xml, "indexers").next().is_none() {
        return Err(Error::Parse("no indexers in the answer".into()));
    }
    let mut out = Vec::new();
    for (start, open_end) in open_tags(xml, "indexer") {
        let tag = &xml[start..open_end];
        let body_end = xml[open_end..]
            .find("</indexer>")
            .map(|e| e + open_end)
            .unwrap_or(xml.len());
        let body = &xml[open_end..body_end];
        let Some(id) = attr(tag, "id").filter(|s| !s.is_empty()) else {
            return Err(Error::Parse("an indexer without an id".into()));
        };
        if attr(tag, "configured").as_deref() != Some("true") {
            continue;
        }
        let title = child_text(body, "title")
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| id.clone());
        out.push(JackettIndexer {
            link: child_text(body, "link").unwrap_or_default(),
            title,
            id,
        });
    }
    Ok(out)
}

// --- capabilities ----------------------------------------------------------------------------

async fn configured(c: &Ctx) -> R<Vec<JackettIndexer>> {
    parse_indexers(&torznab(c, "all", "indexers", &[("configured", "true")]).await?)
}

async fn test(c: Ctx) -> R<()> {
    let xml = torznab(&c, "all", "caps", &[]).await?;
    if let Some(e) = torznab_error(&xml) {
        return Err(e);
    }
    if open_tags(&xml, "caps").next().is_none() {
        return Err(Error::Parse("no Torznab capabilities in the answer".into()));
    }
    Ok(())
}

async fn indexers(c: Ctx) -> R<Vec<Indexer>> {
    Ok(configured(&c)
        .await?
        .into_iter()
        .map(|i| Indexer {
            id: i.id,
            name: i.title,
            url: i.link,
            enabled: true,
            status: None,
        })
        .collect())
}

/// A search only counts as working when it answers an RSS channel; Torznab errors can be 200s.
fn search_ok(xml: &str) -> R<()> {
    if open_tags(xml, "rss").next().is_some() && open_tags(xml, "channel").next().is_some() {
        Ok(())
    } else {
        Err(Error::Parse("not an RSS answer".into()))
    }
}

fn failure_reason(e: &Error) -> String {
    match e {
        Error::Status(n) => format!("HTTP {n}"),
        Error::Unauthorized => "HTTP 401".into(),
        Error::NotFound => "HTTP 404".into(),
        Error::Parse(_) => "Invalid Torznab response".into(),
        Error::Timeout => "Request timed out".into(),
        Error::Tls => "Certificate error".into(),
        Error::Connect => "Connection failed".into(),
        _ => "Test failed".into(),
    }
}

async fn test_all(c: Ctx) -> R<()> {
    let list = configured(&c).await?;
    let mut failures = Vec::new();
    for chunk in list.chunks(CONCURRENCY) {
        let results = join_all(chunk.iter().map(|i| {
            let c = c.clone();
            async move { search_ok(&torznab(&c, &i.id, "search", &[]).await?) }
        }))
        .await;
        for (i, r) in chunk.iter().zip(results) {
            if let Err(e) = r {
                failures.push(format!("{} ({}): {}", i.title, i.id, failure_reason(&e)));
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(Error::Other(format!(
            "{} of {} Jackett indexers failed: {}",
            failures.len(),
            list.len(),
            failures.join(", ")
        )))
    }
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    let list = configured(&c).await?;
    Ok(vec![stat(
        "Configured indexers",
        super::util::thousands(list.len() as f64),
    )])
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEXERS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<indexers>
  <indexer id="1337x" configured="true">
    <title>1337x</title>
    <description>1337X is a Public torrent site</description>
    <link>https://1337x.to/</link>
    <language>en-US</language>
    <type>public</type>
    <caps><server title="Jackett" /><searching><search available="yes" supportedParams="q" /></searching>
      <categories><category id="2000" name="Movies" /></categories></caps>
  </indexer>
  <indexer id="tl" configured="true">
    <title>Torrent &amp; Leech</title>
    <link><![CDATA[https://tl.example/?a=1&b=2]]></link>
  </indexer>
  <indexer id="off" configured="false"><title>Off</title></indexer>
</indexers>"#;

    #[test]
    fn parses_indexers() {
        let i = parse_indexers(INDEXERS).unwrap();
        assert_eq!(i.len(), 2);
        assert_eq!(
            i[0],
            JackettIndexer {
                id: "1337x".into(),
                title: "1337x".into(),
                link: "https://1337x.to/".into()
            }
        );
        assert_eq!(i[1].title, "Torrent & Leech");
        assert_eq!(i[1].link, "https://tl.example/?a=1&b=2");
    }

    #[test]
    fn empty_and_errors() {
        assert!(parse_indexers("<indexers></indexers>").unwrap().is_empty());
        assert!(parse_indexers("<indexers/>").unwrap().is_empty());
        assert!(matches!(
            parse_indexers(r#"<error code="100" description="Invalid API Key" />"#),
            Err(Error::Unauthorized)
        ));
        assert!(matches!(
            parse_indexers("<html></html>"),
            Err(Error::Parse(_))
        ));
    }

    #[test]
    fn search_answers() {
        assert!(
            search_ok(r#"<rss version="2.0"><channel><title>x</title></channel></rss>"#).is_ok()
        );
        assert!(search_ok(r#"<error code="900" description="Cloudflare" />"#).is_err());
        assert_eq!(failure_reason(&Error::Status(502)), "HTTP 502");
    }

    #[test]
    fn xml_bits() {
        assert_eq!(unescape("a &lt;b&gt; &#65;&#x42; & c"), "a <b> AB & c");
        assert_eq!(encode("a b/c"), "a%20b%2Fc");
    }
}
