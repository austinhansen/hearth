//! The "video" widget: a camera feed or video file.

use crate::widgets::{Opt, Registry, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("video", "Video stream", "video")
            .describe(
                "A video file or stream, like a camera feed (MP4, WebM, HLS, or a YouTube link).",
            )
            .size(3, 2)
            .opt(Opt::text("feedUrl", "Video address", ""))
            .opt(Opt::switch("hasAutoPlay", "Play automatically", true))
            .opt(Opt::switch("isMuted", "Muted", true))
            .opt(Opt::switch("hasControls", "Show controls", false)),
    );
}
