//! The "downloads" widget: torrents and usenet jobs across download clients, with pause,
//! resume and delete for people allowed to interact.

use std::cmp::Ordering;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{DownloadAction, DownloadClientItem, DownloadsQuery, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("downloads", "Downloads", "download")
            .describe("What your download clients are fetching and seeding.")
            .integration_categories(&["downloadClient"])
            .size(4, 2)
            .min(2, 1)
            .refresh_interval(10)
            .opt(Opt::multi_select(
                "columns",
                "Columns",
                &["name", "progress", "downSpeed", "time", "state"],
                &[
                    ("id", "Id"),
                    ("actions", "Actions"),
                    ("added", "Added"),
                    ("category", "Category"),
                    ("downSpeed", "Download speed"),
                    ("index", "Position"),
                    ("integration", "Client"),
                    ("name", "Name"),
                    ("progress", "Progress"),
                    ("ratio", "Ratio"),
                    ("received", "Received"),
                    ("sent", "Sent"),
                    ("size", "Size"),
                    ("state", "State"),
                    ("time", "Time left"),
                    ("type", "Type"),
                    ("upSpeed", "Upload speed"),
                ],
            ))
            .opt(Opt::select(
                "defaultSort",
                "Sort by",
                "progress",
                &[
                    ("name", "Name"),
                    ("progress", "Progress"),
                    ("size", "Size"),
                    ("downSpeed", "Download speed"),
                    ("upSpeed", "Upload speed"),
                    ("time", "Time left"),
                    ("added", "Added"),
                    ("ratio", "Ratio"),
                    ("received", "Received"),
                    ("sent", "Sent"),
                    ("index", "Position"),
                    ("type", "Type"),
                ],
            ))
            .opt(Opt::switch(
                "descendingDefaultSort",
                "Descending (newest / largest first)",
                false,
            ))
            .opt(Opt::switch(
                "showCompletedUsenet",
                "Show finished usenet jobs",
                true,
            ))
            .opt(Opt::switch(
                "showCompletedTorrent",
                "Show finished torrents",
                true,
            ))
            .opt(Opt::switch(
                "showCompletedHttp",
                "Show finished HTTP downloads (aria2, slskd)",
                true,
            ))
            .opt(
                Opt::switch("includeArchivedHistory", "Include archived history", false)
                    .help("SABnzbd only: also list finished jobs SABnzbd has archived."),
            )
            .opt(
                Opt::number(
                    "historyWindowDays",
                    "History window (days)",
                    7.0,
                    1.0,
                    3650.0,
                )
                .help("SABnzbd only: how far back to list finished jobs.")
                .when("includeArchivedHistory"),
            )
            .opt(Opt::number(
                "activeTorrentThreshold",
                "Hide finished torrents uploading slower than (KiB/s)",
                0.0,
                0.0,
                1_000_000.0,
            ))
            .opt(Opt::multi_text("categoryFilter", "Categories"))
            .opt(Opt::switch(
                "filterIsWhitelist",
                "Show only those categories (instead of hiding them)",
                false,
            ))
            .opt(
                Opt::switch(
                    "applyFilterToRatio",
                    "Apply the category filter to the ratio",
                    true,
                )
                .help("Torrent clients only."),
            )
            .opt(Opt::number(
                "limitPerIntegration",
                "Items per client",
                50.0,
                1.0,
                1000.0,
            ))
            .opts(Opt::table_layout()),
    );
    r.data.insert("downloads", |c| Box::pin(data(c)));
    r.actions.insert("downloads", |c, p| Box::pin(action(c, p)));
}

/// Adapters are asked for everything so the per-client limit applies only after filtering
/// and sorting (Homarr's `selectDownloadTorrents`); otherwise the first N items could all be
/// finished torrents the filter then drops, hiding active downloads beyond them.
const FETCH_ALL: usize = 10_000;

/// What to keep and in which order, from the widget's options.
struct Selection {
    sort: String,
    descending: bool,
    categories: Vec<String>,
    whitelist: bool,
    show_usenet: bool,
    show_torrent: bool,
    show_http: bool,
    /// Bytes per second.
    threshold: f64,
}

impl Selection {
    fn from_options(c: &WidgetCtx) -> Self {
        Selection {
            sort: c.opt_str("defaultSort").to_string(),
            descending: c.opt_bool("descendingDefaultSort"),
            categories: c.options["categoryFilter"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_lowercase))
                .collect(),
            whitelist: c.opt_bool("filterIsWhitelist"),
            show_usenet: c.opt_bool("showCompletedUsenet"),
            show_torrent: c.opt_bool("showCompletedTorrent"),
            show_http: c.opt_bool("showCompletedHttp"),
            threshold: c.opt_f64("activeTorrentThreshold") * 1024.0,
        }
    }

    fn matches_category(&self, i: &DownloadClientItem) -> bool {
        if self.categories.is_empty() {
            return true;
        }
        let hit = i
            .category
            .iter()
            .flatten()
            .any(|c| self.categories.contains(&c.to_lowercase()));
        hit == self.whitelist
    }

    fn shows_completed(&self, i: &DownloadClientItem) -> bool {
        if i.progress < 1.0 {
            return true;
        }
        match i.kind.as_str() {
            "torrent" => self.show_torrent && i.up_speed.unwrap_or(0.0) >= self.threshold,
            "usenet" => self.show_usenet,
            _ => self.show_http,
        }
    }
}

enum Key<'a> {
    Num(f64),
    Str(&'a str),
}

fn sort_key<'a>(i: &'a DownloadClientItem, sort: &str) -> Option<Key<'a>> {
    Some(match sort {
        "name" => Key::Str(&i.name),
        "type" => Key::Str(&i.kind),
        "progress" => Key::Num(i.progress),
        "size" => Key::Num(i.size),
        "downSpeed" => Key::Num(i.down_speed.unwrap_or(0.0)),
        "upSpeed" => Key::Num(i.up_speed.unwrap_or(0.0)),
        // Unknown time left (0) sorts last.
        "time" if i.time == 0.0 => Key::Num(f64::INFINITY),
        "time" => Key::Num(i.time),
        "added" => Key::Num(i.added.unwrap_or(0.0)),
        "sent" => Key::Num(i.sent.unwrap_or(0.0)),
        "received" => Key::Num(i.received.unwrap_or(i.size * i.progress)),
        "ratio" => Key::Num(match i.sent {
            Some(s) if i.size > 0.0 => s / i.size,
            _ => 0.0,
        }),
        "index" => Key::Num(i.index as f64),
        _ => return None,
    })
}

/// Filter by category, drop hidden finished items, sort, and only then take `limit`.
fn select(items: Vec<DownloadClientItem>, s: &Selection, limit: usize) -> Vec<DownloadClientItem> {
    let mut kept: Vec<_> = items
        .into_iter()
        .filter(|i| s.matches_category(i) && s.shows_completed(i))
        .collect();
    if sort_key(&DownloadClientItem::default(), &s.sort).is_some() {
        kept.sort_by(|a, b| {
            let o = match (sort_key(a, &s.sort), sort_key(b, &s.sort)) {
                (Some(Key::Str(x)), Some(Key::Str(y))) => x.to_lowercase().cmp(&y.to_lowercase()),
                (Some(Key::Num(x)), Some(Key::Num(y))) => x.total_cmp(&y),
                _ => Ordering::Equal,
            };
            if s.descending { o.reverse() } else { o }
        });
    }
    kept.truncate(limit);
    kept
}

/// A torrent client's traffic (bytes uploaded, bytes downloaded) for its share ratio, across
/// all its items before the completed-item filters and the limit, optionally only within the
/// category filter.
fn traffic(items: &[DownloadClientItem], s: &Selection, apply_filter: bool) -> (f64, f64) {
    items
        .iter()
        .filter(|i| !apply_filter || s.matches_category(i))
        .fold((0.0, 0.0), |(u, d), i| {
            (u + i.sent.unwrap_or(0.0), d + i.size * i.progress)
        })
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let limit = c.opt_f64("limitPerIntegration").clamp(1.0, 1000.0) as usize;
    let archived = c.opt_bool("includeArchivedHistory");
    let days = c.opt_f64("historyWindowDays").clamp(1.0, 3650.0) as u32;
    let q = DownloadsQuery {
        limit: FETCH_ALL,
        include_archived_history: archived,
        history_window_days: days,
    };
    let cache_key = if archived {
        format!("downloads:all:archive:{days}")
    } else {
        "downloads:all".to_string()
    };
    let mut out = c
        .each(
            &REGISTRY.downloads,
            &cache_key,
            Duration::from_secs(3),
            |f, ctx| f(ctx, q.clone()),
        )
        .await;
    let s = Selection::from_options(&c);
    let apply_ratio = c.opt_bool("applyFilterToRatio");
    let mut ratios = Vec::with_capacity(out.len());
    for p in &mut out {
        let mut r = None;
        if let Some(d) = &mut p.data {
            if d.status.types.iter().any(|t| t == "torrent") {
                r = Some(traffic(&d.items, &s, apply_ratio));
            }
            d.items = select(std::mem::take(&mut d.items), &s, limit);
        }
        ratios.push(r);
    }
    let mut v = to_value(out)?;
    if let Some(list) = v.as_array_mut() {
        for (p, r) in list.iter_mut().zip(ratios) {
            if let (Some((up, down)), Some(status)) = (r, p.pointer_mut("/data/status")) {
                status["totalUp"] = json!(up);
                status["totalDown"] = json!(down);
            }
        }
    }
    Ok(v)
}

async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    let integration = p["integrationId"].as_str().ok_or("Say which client.")?;
    let a = c.for_action(integration)?;
    let act: DownloadAction =
        serde_json::from_value(p["action"].clone()).map_err(|_| "Unknown action.".to_string())?;
    let f = REGISTRY
        .download_action
        .get(a.kind.as_str())
        .ok_or("This client can't do that.")?;
    f(a.ctx.clone(), act).await.map_err(|e| e.to_string())?;
    Ok(json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, kind: &str, progress: f64, up: f64, time: f64) -> DownloadClientItem {
        DownloadClientItem {
            id: name.into(),
            name: name.into(),
            kind: kind.into(),
            progress,
            up_speed: Some(up),
            time,
            size: 100.0,
            ..Default::default()
        }
    }

    fn sel(sort: &str) -> Selection {
        Selection {
            sort: sort.into(),
            descending: false,
            categories: vec![],
            whitelist: false,
            show_usenet: true,
            show_torrent: false,
            show_http: true,
            threshold: 0.0,
        }
    }

    fn names(v: &[DownloadClientItem]) -> Vec<&str> {
        v.iter().map(|i| i.name.as_str()).collect()
    }

    #[test]
    fn filters_before_limiting() {
        // The first items are finished torrents the filter hides; the active ones still show.
        let mut items: Vec<_> = (0..5)
            .map(|n| item(&format!("done{n}"), "torrent", 1.0, 0.0, 0.0))
            .collect();
        items.push(item("active", "torrent", 0.5, 0.0, 10.0));
        items.push(item("active2", "torrent", 0.2, 0.0, 10.0));
        assert_eq!(
            names(&select(items, &sel("progress"), 2)),
            ["active2", "active"]
        );
    }

    #[test]
    fn sorts_before_limiting_with_unknown_time_last() {
        let items = vec![
            item("unknown", "usenet", 0.1, 0.0, 0.0),
            item("slow", "usenet", 0.1, 0.0, 500.0),
            item("fast", "usenet", 0.1, 0.0, 5.0),
        ];
        assert_eq!(
            names(&select(items.clone(), &sel("time"), 2)),
            ["fast", "slow"]
        );
        let mut d = sel("time");
        d.descending = true;
        assert_eq!(names(&select(items, &d, 1)), ["unknown"]);
    }

    #[test]
    fn completed_filters_per_type() {
        let items = vec![
            item("t", "torrent", 1.0, 2048.0, 0.0),
            item("u", "usenet", 1.0, 0.0, 0.0),
            item("h", "miscellaneous", 1.0, 0.0, 0.0),
        ];
        let mut s = sel("name");
        s.show_torrent = true;
        s.threshold = 1024.0;
        s.show_http = false;
        assert_eq!(names(&select(items.clone(), &s, 10)), ["t", "u"]);
        s.threshold = 4096.0;
        s.show_http = true;
        s.show_usenet = false;
        assert_eq!(names(&select(items, &s, 10)), ["h"]);
    }

    #[test]
    fn category_filter_and_ratio() {
        let mut a = item("a", "torrent", 1.0, 0.0, 0.0);
        a.category = Some(vec!["Movies".into()]);
        a.sent = Some(200.0);
        let mut b = item("b", "torrent", 0.5, 0.0, 0.0);
        b.sent = Some(0.0);
        let mut s = sel("name");
        s.show_torrent = true;
        s.categories = vec!["movies".into()];
        assert_eq!(names(&select(vec![a.clone(), b.clone()], &s, 10)), ["b"]);
        s.whitelist = true;
        assert_eq!(names(&select(vec![a.clone(), b.clone()], &s, 10)), ["a"]);
        let items = [a, b];
        assert_eq!(traffic(&items, &s, true), (200.0, 100.0));
        assert_eq!(traffic(&items, &s, false), (200.0, 150.0));
    }
}
