//! The "countdown" widget: time left until one or more dates. Runs in the browser.

use crate::widgets::{Opt, Registry, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("countdown", "Countdown", "hourglass")
            .describe("Days, hours and minutes until a date.")
            .size(2, 1)
            .opt(Opt::text("title", "What it counts down to", ""))
            .opt(Opt::date_time("target", "Date and time"))
            .opt(Opt::switch(
                "showProgress",
                "Show progress since it was set",
                true,
            ))
            .opt(Opt::switch("showSeconds", "Show seconds", false)),
    );
}
