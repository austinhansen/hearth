//! The "clock" widget: time and date, in this browser's zone or a chosen one.

use crate::widgets::{Opt, Registry, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("clock", "Clock", "clock")
            .describe("The time and date, here or anywhere.")
            .size(2, 1)
            .opt(Opt::switch("customTitleToggle", "Show a title", false))
            .opt(Opt::text("customTitle", "Title", "").when("customTitleToggle"))
            .opt(Opt::switch("is24HourFormat", "24-hour time", true))
            .opt(Opt::switch("showSeconds", "Show seconds", false))
            .opt(Opt::switch(
                "useCustomTimezone",
                "Use another time zone",
                false,
            ))
            .opt(Opt::timezone("timezone", "Time zone", "Europe/London").when("useCustomTimezone"))
            .opt(Opt::switch("showDate", "Show the date", true))
            .opt(
                Opt::select(
                    "dateFormat",
                    "Date format",
                    "dddd, MMMM D",
                    &[
                        ("dddd, MMMM D", "Monday, January 5"),
                        ("dddd, D MMMM", "Monday, 5 January"),
                        ("MMM D", "Jan 5"),
                        ("D MMM", "5 Jan"),
                        ("YYYY-MM-DD", "2026-01-05"),
                        ("DD/MM/YYYY", "05/01/2026"),
                        ("MM/DD/YYYY", "01/05/2026"),
                    ],
                )
                .when("showDate"),
            ),
    );
}
