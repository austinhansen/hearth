//! The "audioStats" widget: library and playback numbers from Navidrome or Audiobookshelf,
//! with what's playing on Navidrome. Ported from Homarr's widgets/src/audio-stats and
//! api/router/widgets/audio-stats.ts.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{CurrentSessionsInput, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    let def = WidgetDef::new("audioStats", "Audio stats", "music")
        .describe("Library and playback statistics from Navidrome or Audiobookshelf.")
        .integrations(&["navidrome", "audiobookshelf"])
        .size(2, 2)
        .refresh(60)
        .max_integrations(1)
        .opt(
            Opt::switch("showArtists", "Show artists", true)
                .help("The number of artists in your music library (Navidrome)."),
        )
        .opt(
            Opt::switch("showAlbums", "Show albums", true)
                .help("The number of albums in your music library (Navidrome)."),
        )
        .opt(
            Opt::switch("showSongs", "Show songs", true)
                .help("The number of songs in your music library (Navidrome)."),
        )
        .opt(
            Opt::switch("showLibraryCount", "Show library count", true)
                .help("The number of libraries on your instance (Audiobookshelf)."),
        )
        .opt(
            Opt::switch("showAudiobooks", "Show audiobooks", true)
                .help("The number of audiobooks across all libraries (Audiobookshelf)."),
        )
        .opt(
            Opt::switch("showPodcasts", "Show podcasts", true)
                .help("The number of podcasts across all libraries (Audiobookshelf)."),
        )
        .opt(
            Opt::switch("showListeningTime", "Show listening time", true)
                .help("Your total listening time (Audiobookshelf)."),
        )
        .opt(
            Opt::switch("showActiveSessions", "Show active sessions", true)
                .help("The number of playback sessions open now (Audiobookshelf)."),
        )
        .opt(
            Opt::switch("compactMode", "Compact mode", false)
                .help("Smaller tiles, for small widget sizes."),
        );
    r.add(def);
    r.data.insert("audioStats", |c| Box::pin(data(c)));
}

/// The library numbers, plus Navidrome's sessions (`sessions` beside `data`).
async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let stats = super::tracearr::each_extra(&c, "audioStats", Duration::from_secs(60)).await;
    let q = CurrentSessionsInput {
        show_only_playing: true,
    };
    let sessions = c
        .each(
            &REGISTRY.media_sessions,
            "mediaSessions:true",
            Duration::from_secs(8),
            |f, ctx| f(ctx, q.clone()),
        )
        .await;
    let mut out = Vec::new();
    for (s, p) in stats.into_iter().zip(sessions) {
        let mut v = to_value(s)?;
        if p.integration.kind == "navidrome" {
            v["sessions"] = json!(p.data.unwrap_or_default());
        }
        out.push(v);
    }
    Ok(Value::Array(out))
}
