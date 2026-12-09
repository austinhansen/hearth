//! The "rssFeed" widget: the latest posts from RSS, Atom or JSON feeds.

use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::integrations::{self, Error};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

const DEFAULT_DESCRIPTION_LENGTH: usize = 250;
const MAX_DESCRIPTION_LENGTH: usize = 5000;
/// Titles aren't limited by an option, but a broken feed shouldn't send pages of one.
const MAX_TITLE_LENGTH: usize = 1000;

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("rssFeed", "RSS feeds", "rss")
            .describe("The latest posts from news sites and blogs.")
            .size(2, 3)
            .refresh(600)
            .opt(Opt::multi_text("feedUrls", "Feed addresses"))
            .opt(Opt::number(
                "maximumAmountPosts",
                "Posts to show",
                100.0,
                1.0,
                200.0,
            ))
            .opt(Opt::number(
                "textLinesClamp",
                "Lines of description",
                5.0,
                1.0,
                50.0,
            ))
            .opt(
                Opt::number(
                    "descriptionMaxLength",
                    "Description length",
                    DEFAULT_DESCRIPTION_LENGTH as f64,
                    1.0,
                    MAX_DESCRIPTION_LENGTH as f64,
                )
                .help("The most characters of each post's description to keep."),
            )
            .opt(Opt::switch("hideDescription", "Hide descriptions", false))
            .opt(Opt::switch("hideFeedTitle", "Hide the feed name", false))
            .opt(Opt::switch(
                "hideBackgroundImage",
                "Hide the faded image behind posts",
                false,
            ))
            .opt(Opt::switch("showPosterImage", "Show images", false))
            .opt(
                Opt::slider("thumbnailWidth", "Image width", 140.0, 40.0, 400.0, 10.0)
                    .when("showPosterImage"),
            )
            .opt(
                Opt::slider("thumbnailHeight", "Image height", 140.0, 40.0, 400.0, 10.0)
                    .when("showPosterImage"),
            )
            .opt(Opt::switch("enableRtl", "Right-to-left text", false)),
    );
    r.data.insert("rssFeed", |c| Box::pin(data(c)));
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Post {
    feed: String,
    title: String,
    link: String,
    description: String,
    image: Option<String>,
    published: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FeedOut {
    url: String,
    title: String,
    posts: Vec<Post>,
}

/// Strip tags from an HTML description, roughly, for a plain-text preview.
fn plain(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    let out = out
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most `max` characters of `s`, with an ellipsis when some were cut.
fn clip(s: String, max: usize) -> String {
    match s.char_indices().nth(max) {
        None => s,
        Some((end, _)) => format!("{}…", s[..end].trim_end()),
    }
}

async fn fetch(
    client: reqwest::Client,
    url: String,
    description_length: usize,
) -> integrations::R<FeedOut> {
    let bytes = integrations::send(client.get(&url)).await?.bytes().await?;
    parse(url, &bytes, description_length)
}

fn parse(url: String, bytes: &[u8], description_length: usize) -> integrations::R<FeedOut> {
    let feed = feed_rs::parser::parse(bytes).map_err(|e| Error::Parse(e.to_string()))?;
    let title = feed.title.map(|t| t.content).unwrap_or_else(|| url.clone());
    let posts = feed
        .entries
        .into_iter()
        .map(|e| {
            let link = e.links.first().map(|l| l.href.clone()).unwrap_or_default();
            let description = e
                .summary
                .map(|s| s.content)
                .or_else(|| e.content.and_then(|c| c.body))
                .map(|d| clip(plain(&d), description_length))
                .unwrap_or_default();
            let image = e
                .media
                .iter()
                .flat_map(|m| {
                    m.thumbnails.iter().map(|t| t.image.uri.clone()).chain(
                        m.content
                            .iter()
                            .filter_map(|c| c.url.as_ref().map(|u| u.to_string())),
                    )
                })
                .next();
            Post {
                feed: title.clone(),
                title: e
                    .title
                    .map(|t| clip(plain(&t.content), MAX_TITLE_LENGTH))
                    .unwrap_or_default(),
                link,
                description,
                image,
                // feed-rs dates are jiff's; the widget sorts and serializes chrono's.
                published: e.published.or(e.updated).and_then(|z| {
                    chrono::DateTime::from_timestamp_millis(z.timestamp().as_millisecond())
                }),
            }
        })
        .collect();
    Ok(FeedOut { url, title, posts })
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let urls: Vec<String> = c.options["feedUrls"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| u.as_str())
        .map(|u| u.trim().to_string())
        .filter(|u| crate::db::is_http(u))
        .take(30)
        .collect();
    if urls.is_empty() {
        return Err("Add a feed address in this widget's settings.".into());
    }
    let description_length =
        (c.opt_f64("descriptionMaxLength") as usize).clamp(1, MAX_DESCRIPTION_LENGTH);
    let feeds = join_all(urls.into_iter().map(|u| {
        let client = c.st.client.clone();
        // Descriptions are cut when the feed is read, so the length is part of the key.
        let key = format!("rss:{description_length}:{u}");
        async move {
            match integrations::cached(
                key,
                Duration::from_secs(600),
                fetch(client, u.clone(), description_length),
            )
            .await
            {
                Ok(f) => serde_json::json!({ "url": u, "title": f.title, "posts": f.posts }),
                Err(e) => serde_json::json!({ "url": u, "error": e.to_string() }),
            }
        }
    }))
    .await;
    // All posts, newest first.
    let mut posts: Vec<Post> = feeds
        .iter()
        .flat_map(|f| f["posts"].as_array().cloned().unwrap_or_default())
        .filter_map(|p| serde_json::from_value(p).ok())
        .collect();
    posts.sort_by_key(|p| std::cmp::Reverse(p.published));
    posts.truncate(c.opt_f64("maximumAmountPosts").max(1.0) as usize);
    let errors: Vec<Value> = feeds
        .iter()
        .filter(|f| f.get("error").is_some())
        .cloned()
        .collect();
    to_value(serde_json::json!({ "posts": posts, "errors": errors }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_dates() {
        let rss = br#"<?xml version="1.0"?><rss version="2.0"><channel><title>T</title>
            <item><title>Old</title><pubDate>Tue, 01 Dec 2026 09:30:00 +0100</pubDate></item>
            <item><title>Undated</title></item>
            </channel></rss>"#;
        let out = super::parse("https://example.com/feed".into(), rss, 250).unwrap();
        assert_eq!(
            out.posts[0].published.unwrap().to_rfc3339(),
            "2026-12-01T08:30:00+00:00"
        );
        assert!(out.posts[1].published.is_none());
    }

    #[test]
    fn strips_tags() {
        assert_eq!(
            super::plain("<p>Hello <b>you</b> &amp; me</p>"),
            "Hello you & me"
        );
    }

    #[test]
    fn clips_descriptions() {
        let rss = r#"<?xml version="1.0"?><rss version="2.0"><channel><title>T</title>
            <item><title>A</title><description>Grüße aus Köln, wie geht's?</description></item>
            <item><title>B</title><description>Short</description></item>
            </channel></rss>"#;
        let out = super::parse("https://example.com/feed".into(), rss.as_bytes(), 10).unwrap();
        // Ten characters, not bytes, then an ellipsis; trailing space dropped.
        assert_eq!(out.posts[0].description, "Grüße aus…");
        assert_eq!(out.posts[1].description, "Short");
    }

    #[test]
    fn clips_on_character_boundaries() {
        assert_eq!(super::clip("ééé".into(), 2), "éé…");
        assert_eq!(super::clip("ééé".into(), 3), "ééé");
        assert_eq!(super::clip(String::new(), 1), "");
    }
}
