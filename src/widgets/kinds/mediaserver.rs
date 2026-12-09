//! The "mediaServer" widget: who is streaming what from Jellyfin, Emby, Plex, Navidrome and
//! Tautulli, and who is reading or listening in BookOrbit (through OrbitWatch).
//! Ported from Homarr's widgets/src/media-server and api/router/widgets/media-server.ts.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use crate::integrations::{CurrentSessionsInput, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("mediaServer", "Current media server streams", "video")
            .describe("Show the current streams on your media servers.")
            .integration_categories(&["mediaService"])
            .size(3, 2)
            .refresh_interval(10)
            .opt(Opt::switch("showOnlyPlaying", "Show only currently playing", true).help("Not every media server supports this."))
            .opt(Opt::switch("showBitrate", "Show bitrate", true).help("Show the current playback bitrate next to the location."))
            .opt(Opt::switch("showLocation", "Show location", true).help("Show whether the stream is on your LAN or WAN."))
            .opt(
                Opt::number("detailedSessionLimit", "Detailed stats up to", 2.0, 0.0, 10.0)
                    .help("While this many streams or fewer are active, each one gets a row of extra stats. Set to 0 to keep rows compact."),
            ),
    );
    r.data.insert("mediaServer", |c| Box::pin(data(c)));
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let q = CurrentSessionsInput {
        show_only_playing: c.opt_bool("showOnlyPlaying"),
    };
    let key = format!("mediaSessions:{}", q.show_only_playing);
    to_value(
        c.each(
            &REGISTRY.media_sessions,
            &key,
            Duration::from_secs(8),
            |f, ctx| f(ctx, q.clone()),
        )
        .await,
    )
}
