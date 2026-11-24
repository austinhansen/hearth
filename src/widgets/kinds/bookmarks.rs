//! The "bookmarks" widget: several apps from the catalogue as a list or grid of links.

use crate::widgets::{Opt, Registry, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("bookmarks", "Bookmarks", "bookmark")
            .describe("A titled group of links to your apps.")
            .size(2, 2)
            .opt(Opt::text("title", "Title", ""))
            .opt(Opt::select(
                "layout",
                "Layout",
                "column",
                &[
                    ("row", "Row"),
                    ("column", "Column"),
                    ("grid", "Grid"),
                    ("gridHorizontal", "Horizontal grid"),
                ],
            ))
            .opt(Opt::switch("hideTitle", "Hide the title", false))
            .opt(Opt::switch("hideIcons", "Hide icons", false))
            .opt(Opt::switch("hideHostnames", "Hide addresses", false))
            .opt(Opt::switch("openNewTab", "Open in a new tab", true))
            .opt(Opt::apps("items", "Apps")),
    );
}
