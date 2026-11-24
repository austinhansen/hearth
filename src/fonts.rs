//! Display fonts: the face a board uses for its title, the clock, headings and other big
//! figures. Body text is always Inter. Every font is bundled under `static/vendor/`, so boards
//! work offline, and a page only downloads the one its board uses.

pub struct Font {
    pub id: &'static str,
    pub label: &'static str,
    /// The CSS `font-family` value, with fallbacks.
    pub family: &'static str,
    /// Served from `/assets/vendor/`.
    pub file: &'static str,
    /// For faces whose digits differ in width: the widest digit, in em. Ticking numbers (the
    /// clock, countdowns, timers) put each digit in a slot this wide, so they don't shift as they
    /// change. `None` when the font's own tabular figures already line up.
    pub figure_width: Option<&'static str>,
}

pub const DEFAULT: &str = "bricolage";

pub const FONTS: &[Font] = &[
    Font {
        id: "bricolage",
        label: "Bricolage Grotesque",
        family: "'Bricolage Grotesque', ui-sans-serif, system-ui, sans-serif",
        file: "bricolage-grotesque.woff2",
        figure_width: None,
    },
    Font {
        id: "outfit",
        label: "Outfit",
        family: "'Outfit', ui-sans-serif, system-ui, sans-serif",
        file: "outfit.woff2",
        figure_width: None,
    },
    Font {
        id: "manrope",
        label: "Manrope",
        family: "'Manrope', ui-sans-serif, system-ui, sans-serif",
        file: "manrope.woff2",
        figure_width: None,
    },
    Font {
        id: "geist",
        label: "Geist",
        family: "'Geist', ui-sans-serif, system-ui, sans-serif",
        file: "geist.woff2",
        figure_width: None,
    },
    Font {
        id: "fraunces",
        label: "Fraunces",
        family: "'Fraunces', ui-serif, Georgia, serif",
        file: "fraunces.woff2",
        figure_width: Some("0.57em"),
    },
    Font {
        id: "newsreader",
        label: "Newsreader",
        family: "'Newsreader', ui-serif, Georgia, serif",
        file: "newsreader.woff2",
        figure_width: None,
    },
    Font {
        id: "literata",
        label: "Literata",
        family: "'Literata', ui-serif, Georgia, serif",
        file: "literata.woff2",
        figure_width: None,
    },
    Font {
        id: "instrument-serif",
        label: "Instrument Serif",
        family: "'Instrument Serif', ui-serif, Georgia, serif",
        file: "instrument-serif.woff2",
        figure_width: Some("0.46em"),
    },
];

pub fn get(id: &str) -> Option<&'static Font> {
    FONTS.iter().find(|f| f.id == id)
}

/// The font for `id`, or the default for an unknown one.
pub fn or_default(id: &str) -> &'static Font {
    get(id).unwrap_or_else(|| get(DEFAULT).expect("the default font exists"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERIF: &str = "ui-serif, Georgia, serif";
    const SANS: &str = "ui-sans-serif, system-ui, sans-serif";

    #[test]
    fn every_font_is_bundled_and_falls_back_sensibly() {
        for f in FONTS {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("static/vendor")
                .join(f.file);
            assert!(path.exists(), "{} is missing", path.display());
            assert!(
                f.family.ends_with(SERIF) || f.family.ends_with(SANS),
                "{} has no fallback",
                f.id
            );
        }
        assert_eq!(or_default("comic-sans").id, DEFAULT);
    }
}
