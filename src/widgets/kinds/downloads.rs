//! The "downloads" widget: torrents and usenet jobs across download clients, with pause,
//! resume and delete for people allowed to interact.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{DownloadAction, DownloadsQuery, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("downloads", "Downloads", "download")
            .describe("What your download clients are fetching and seeding.")
            .integration_categories(&["downloadClient"])
            .size(4, 2)
            .min(2, 1)
            .refresh(5)
            .opt(Opt::multi_select(
                "columns",
                "Columns",
                &["integration", "name", "progress", "time", "actions"],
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
                    ("upSpeed", "Upload speed"),
                ],
            ))
            .opt(Opt::select(
                "defaultSort",
                "Sort by",
                "added",
                &[
                    ("added", "Added"),
                    ("name", "Name"),
                    ("progress", "Progress"),
                    ("size", "Size"),
                    ("downSpeed", "Download speed"),
                    ("upSpeed", "Upload speed"),
                    ("index", "Position"),
                ],
            ))
            .opt(Opt::switch(
                "descendingDefaultSort",
                "Newest / largest first",
                true,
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

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let limit = c.opt_f64("limitPerIntegration").clamp(1.0, 1000.0) as usize;
    let q = DownloadsQuery { limit };
    let mut out = c
        .each(
            &REGISTRY.downloads,
            &format!("downloads:{limit}"),
            Duration::from_secs(3),
            |f, ctx| f(ctx, q.clone()),
        )
        .await;
    let cats: Vec<String> = c.options["categoryFilter"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_lowercase))
        .collect();
    let whitelist = c.opt_bool("filterIsWhitelist");
    let threshold = c.opt_f64("activeTorrentThreshold") * 1024.0;
    let (show_usenet, show_torrent) = (
        c.opt_bool("showCompletedUsenet"),
        c.opt_bool("showCompletedTorrent"),
    );
    for p in &mut out {
        if let Some(d) = &mut p.data {
            d.items.retain(|i| {
                let done = i.progress >= 1.0;
                if done && i.kind == "usenet" && !show_usenet {
                    return false;
                }
                if done
                    && i.kind == "torrent"
                    && (!show_torrent || i.up_speed.unwrap_or(0.0) < threshold)
                {
                    return false;
                }
                if cats.is_empty() {
                    return true;
                }
                let hit = i
                    .category
                    .iter()
                    .flatten()
                    .any(|c| cats.contains(&c.to_lowercase()));
                hit == whitelist
            });
        }
    }
    to_value(out)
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
