//! The "mediaRequests-requestStats" widget: request counts and the people who request most,
//! from Overseerr, Jellyseerr and Seerr. Ported from Homarr's
//! widgets/src/media-requests/stats and api/router/widgets/media-requests.ts.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::integrations::REGISTRY;
use crate::widgets::{Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new(
            "mediaRequests-requestStats",
            "Media requests stats",
            "stats",
        )
        .describe("Statistics about your media requests.")
        .integration_categories(&["mediaRequest"])
        .size(2, 2)
        .refresh(60),
    );
    r.data
        .insert("mediaRequests-requestStats", |c| Box::pin(data(c)));
    // Searching and requesting, as in the request list.
    r.actions.insert("mediaRequests-requestStats", |c, p| {
        Box::pin(super::mediarequests_requestlist::action(c, p))
    });
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    to_value(
        c.each(
            &REGISTRY.media_request_stats,
            "mediaRequestStats",
            Duration::from_secs(60),
            |f, ctx| f(ctx),
        )
        .await,
    )
}
