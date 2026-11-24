//! The "immich-serverStats" widget: users, photos, videos and storage on an Immich server,
//! and its largest albums when the item is tall enough.
//! Ported from Homarr's widgets/src/immich/server-stats.

use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use serde_json::{Value, json};

use crate::integrations::{self, REGISTRY};
use crate::widgets::{
    IntegrationRef, Opt, PerIntegration, Registry, WidgetCtx, WidgetDef, to_value,
};

/// Albums listed in the tall layout (Homarr's MAX_ADVANCED_ALBUMS).
const MAX_ALBUMS: u64 = 50;

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("immich-serverStats", "Immich server stats", "image")
            .describe("Information about your Immich instance.")
            .integrations(&["immich"])
            .max_integrations(1)
            .size(2, 2)
            .min(1, 1)
            .refresh(300)
            .opt(
                Opt::switch("showUsers", "Show users", true)
                    .help("Show count of users on your instance."),
            )
            .opt(
                Opt::switch("showPhotos", "Show photos", true)
                    .help("Show count of photos on your instance."),
            )
            .opt(
                Opt::switch("showVideos", "Show videos", true)
                    .help("Show count of videos on your instance."),
            )
            .opt(
                Opt::switch("showStorage", "Show storage", true)
                    .help("Show the total amount of storage used."),
            ),
    );
    r.data.insert("immich-serverStats", |c| Box::pin(data(c)));
}

/// Run the integration-specific capability `(kind, name)` on every attached integration,
/// caching each result for `ttl`. Shared by the Immich and Paperless-ngx widgets.
pub async fn each_extra(
    c: &WidgetCtx,
    name: &'static str,
    args: Value,
    ttl: Duration,
) -> Vec<PerIntegration<Value>> {
    let futs = c.integrations.iter().map(|a| {
        let r = IntegrationRef {
            id: a.id.clone(),
            name: a.name.clone(),
            kind: a.kind.clone(),
            interact: a.interact,
        };
        let f = REGISTRY
            .extra
            .iter()
            .find(|((k, n), _)| *k == a.kind && *n == name)
            .map(|(_, f)| *f);
        let key = format!("{}:{name}:{args}", a.id);
        let fut = f.map(|f| f(a.ctx.clone(), args.clone()));
        async move {
            let Some(fut) = fut else {
                return PerIntegration {
                    integration: r,
                    data: None,
                    error: Some("This integration can't show this widget.".into()),
                };
            };
            match integrations::cached(key, ttl, fut).await {
                Ok(d) => PerIntegration {
                    integration: r,
                    data: Some(d),
                    error: None,
                },
                Err(e) => PerIntegration {
                    integration: r,
                    data: None,
                    error: Some(e.to_string()),
                },
            }
        }
    });
    join_all(futs).await
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let (stats, albums) = tokio::join!(
        each_extra(&c, "serverStats", Value::Null, Duration::from_secs(300)),
        each_extra(
            &c,
            "albums",
            json!({ "limit": MAX_ALBUMS }),
            Duration::from_secs(900)
        ),
    );
    // One result per integration: the stats, with the album list alongside (an album
    // failure only hides the list).
    let out: Vec<Value> = stats
        .into_iter()
        .zip(albums)
        .map(|(mut s, a)| {
            if let Some(d) = &mut s.data {
                d["albums"] = a.data.unwrap_or(Value::Null);
            }
            serde_json::to_value(s).unwrap_or(Value::Null)
        })
        .collect();
    to_value(out)
}
