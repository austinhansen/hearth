//! The "app" widget: one app from the catalogue, with its status light.

use crate::widgets::{Opt, Registry, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("app", "App", "app")
            .describe("A link to one of your apps, with its icon and whether it's up.")
            .size(1, 1)
            .opt(Opt::app("appId", "App"))
            .opt(Opt::select(
                "openIn",
                "Open in",
                "sameTab",
                &[("sameTab", "This tab"), ("newTab", "A new tab")],
            ))
            .opt(Opt::switch("showTitle", "Show the name", true))
            .opt(Opt::select(
                "descriptionDisplayMode",
                "Description",
                "tooltip",
                &[
                    ("normal", "Under the name"),
                    ("tooltip", "On hover"),
                    ("hidden", "Hidden"),
                ],
            ))
            .opt(Opt::select(
                "layout",
                "Layout",
                "column",
                &[
                    ("column", "Icon above"),
                    ("row", "Icon beside"),
                    ("row-reverse", "Icon after"),
                ],
            ))
            .opt(Opt::switch("pingEnabled", "Show whether it's up", true)),
    );
}
