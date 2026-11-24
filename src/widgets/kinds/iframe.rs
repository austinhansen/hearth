//! The "iframe" widget: another web page embedded in the board.

use crate::widgets::{Opt, Registry, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("iframe", "Embedded page", "frame")
            .describe("Show another web page inside the board. Some sites refuse to be embedded.")
            .size(3, 2)
            .opt(Opt::text("embedUrl", "Address", "https://"))
            .opt(Opt::switch("allowFullScreen", "Allow full screen", false))
            .opt(Opt::switch("allowScrolling", "Allow scrolling", true))
            .opt(Opt::switch("allowPayment", "Allow payments", false))
            .opt(Opt::switch("allowAutoPlay", "Allow autoplay", false))
            .opt(Opt::switch(
                "allowMicrophone",
                "Allow the microphone",
                false,
            ))
            .opt(Opt::switch("allowCamera", "Allow the camera", false))
            .opt(Opt::switch("allowGeolocation", "Allow location", false))
            .opt(Opt::switch("allowModals", "Allow pop-up dialogs", false)),
    );
}
