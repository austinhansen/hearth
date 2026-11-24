//! Built-in backgrounds: generated SVG landscapes and bundled photo and art wallpapers.
//!
//! Each vector scene is generated once from a fixed seed (ridgelines by midpoint displacement,
//! forests and stars by a small PRNG), so it looks hand-made but is identical on every
//! load. Moving parts (aurora curtains, colour fields) sit in their own HTML layers so the
//! browser can composite them on the GPU instead of re-blurring SVG every frame. Image
//! wallpapers are local WebP assets, so the whole collection also works offline.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::LazyLock;

pub const DEFAULT: &str = "dusk";

pub struct Scene {
    pub id: &'static str,
    pub label: &'static str,
    /// The section this scene belongs to in Appearance settings.
    pub group: &'static str,
    /// RGB triplets (CSS `rgb()` space syntax) for the glass tint and its shadows.
    pub tint: &'static str,
    pub shadow: &'static str,
    pub accent: &'static str,
    pub ink: &'static str,
    /// Shown while the page paints, and under transparent edges.
    pub base: &'static str,
    /// The glass a board uses on this scene unless it sets its own.
    pub glass: Glass,
    /// A file under `static/wallpapers/`; vector scenes draw their markup instead.
    image: Option<&'static str>,
    draw: fn() -> String,
}

/// A scene's default frost (blur in px), glass tint and background dim (in percent), and
/// `frost`: the brightness of the scene behind the glass, in percent, so text on the glass keeps
/// its contrast over bright images without the glass itself turning opaque.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    pub blur: i32,
    pub glass: i32,
    pub dim: i32,
    pub frost: i32,
}

/// The painted scenes are dark and smooth, so a light frost is enough.
const PAINTED: Glass = Glass {
    blur: 18,
    glass: 22,
    dim: 10,
    frost: 100,
};

/// Photos and paintings have fine detail and bright patches: a heavier frost, and the scene behind
/// the glass darkened. `dim` and `frost` are measured from each image so secondary text on the
/// glass stays at 4.5:1 or better; `dev/scene-glass.py` works them out for a new wallpaper.
const fn photo(dim: i32, frost: i32) -> Glass {
    Glass {
        blur: 28,
        glass: 30,
        dim,
        frost,
    }
}

pub const SCENES: &[Scene] = &[
    Scene {
        id: "dusk",
        label: "Dusk",
        group: "Vector",
        tint: "40 22 60",
        shadow: "22 8 34",
        accent: "#ffb48c",
        ink: "#fcf2ee",
        base: "#1b1434",
        glass: PAINTED,
        image: None,
        draw: dusk,
    },
    Scene {
        id: "aurora",
        label: "Aurora",
        group: "Vector",
        tint: "10 30 46",
        shadow: "0 6 14",
        accent: "#62f0b4",
        ink: "#eef8f6",
        base: "#050c18",
        glass: PAINTED,
        image: None,
        draw: aurora,
    },
    Scene {
        id: "tide",
        label: "Tide",
        group: "Vector",
        tint: "14 44 68",
        shadow: "4 16 30",
        accent: "#a4d7ec",
        ink: "#eff6fa",
        base: "#0b2238",
        glass: PAINTED,
        image: None,
        draw: tide,
    },
    Scene {
        id: "grove",
        label: "Grove",
        group: "Vector",
        tint: "18 42 34",
        shadow: "4 18 14",
        accent: "#eadb9f",
        ink: "#f4f7ef",
        base: "#18302a",
        glass: PAINTED,
        image: None,
        draw: grove,
    },
    Scene {
        id: "ember",
        label: "Ember",
        group: "Vector",
        tint: "54 16 26",
        shadow: "26 4 10",
        accent: "#ff9d5e",
        ink: "#fdf1e9",
        base: "#1a0a12",
        glass: PAINTED,
        image: None,
        draw: ember,
    },
    Scene {
        id: "bloom",
        label: "Bloom",
        group: "Vector",
        tint: "36 20 64",
        shadow: "14 6 32",
        accent: "#ff93b9",
        ink: "#fcf3fb",
        base: "#140b2a",
        glass: PAINTED,
        image: None,
        draw: bloom,
    },
    Scene {
        id: "architecture-museum",
        label: "Modern Museum",
        group: "Architecture",
        tint: "38 45 52",
        shadow: "10 16 20",
        accent: "#7fc4d8",
        ink: "#f5f8fa",
        base: "#1b252c",
        glass: photo(20, 50),
        image: Some("architecture-museum.webp"),
        draw: String::new,
    },
    Scene {
        id: "architecture-facade",
        label: "Glass & Steel",
        group: "Architecture",
        tint: "24 29 38",
        shadow: "5 8 14",
        accent: "#e2bc8a",
        ink: "#f4f3ef",
        base: "#111720",
        glass: photo(10, 50),
        image: Some("architecture-facade.webp"),
        draw: String::new,
    },
    Scene {
        id: "architecture-curves",
        label: "Monolith",
        group: "Architecture",
        tint: "28 34 44",
        shadow: "5 9 16",
        accent: "#b9c7dc",
        ink: "#f2f5f8",
        base: "#161c25",
        glass: photo(10, 70),
        image: Some("architecture-curves.webp"),
        draw: String::new,
    },
    Scene {
        id: "nature-alpine",
        label: "Alpine Lake",
        group: "Nature",
        tint: "18 54 62",
        shadow: "4 18 24",
        accent: "#f0cd8b",
        ink: "#f0f7f5",
        base: "#0c2830",
        glass: photo(15, 60),
        image: Some("nature-alpine.webp"),
        draw: String::new,
    },
    Scene {
        id: "nature-coast",
        label: "Sunlit Coast",
        group: "Nature",
        tint: "20 62 70",
        shadow: "5 22 28",
        accent: "#ffd1a3",
        ink: "#f2f9f8",
        base: "#10363e",
        glass: photo(20, 55),
        image: Some("nature-coast.webp"),
        draw: String::new,
    },
    Scene {
        id: "nature-forest",
        label: "Forest Light",
        group: "Nature",
        tint: "22 46 32",
        shadow: "5 18 10",
        accent: "#e3c788",
        ink: "#f2f6ec",
        base: "#102218",
        glass: photo(10, 95),
        image: Some("nature-forest.webp"),
        draw: String::new,
    },
    Scene {
        id: "water-lilies",
        label: "Water Lilies",
        group: "Paintings",
        tint: "34 58 66",
        shadow: "10 20 24",
        accent: "#d6d59c",
        ink: "#f2f6ee",
        base: "#14282e",
        glass: photo(15, 60),
        image: Some("water-lilies.webp"),
        draw: String::new,
    },
    Scene {
        id: "great-wave",
        label: "The Great Wave",
        group: "Paintings",
        tint: "30 52 68",
        shadow: "10 16 22",
        accent: "#e8c891",
        ink: "#f5f3e9",
        base: "#16232d",
        glass: photo(20, 50),
        image: Some("great-wave.webp"),
        draw: String::new,
    },
    Scene {
        id: "poets-garden",
        label: "The Poet’s Garden",
        group: "Paintings",
        tint: "52 58 24",
        shadow: "18 20 6",
        accent: "#f2cf71",
        ink: "#f7f5e8",
        base: "#252b14",
        glass: photo(10, 70),
        image: Some("poets-garden.webp"),
        draw: String::new,
    },
    Scene {
        id: "grande-jatte",
        label: "La Grande Jatte",
        group: "Paintings",
        tint: "38 58 40",
        shadow: "12 20 10",
        accent: "#f0cc8b",
        ink: "#f5f6ec",
        base: "#1b2a1c",
        glass: photo(10, 60),
        image: Some("grande-jatte.webp"),
        draw: String::new,
    },
    Scene {
        id: "abstract-spectrum",
        label: "Chromatic Flow",
        group: "Abstract",
        tint: "24 24 46",
        shadow: "6 5 18",
        accent: "#ff8e70",
        ink: "#f4f2fa",
        base: "#0b0c18",
        glass: photo(10, 90),
        image: Some("abstract-spectrum.webp"),
        draw: String::new,
    },
    Scene {
        id: "abstract-fluid",
        label: "Pastel Current",
        group: "Abstract",
        tint: "62 32 58",
        shadow: "24 8 24",
        accent: "#ffc0dd",
        ink: "#fff4fb",
        base: "#241425",
        glass: photo(20, 60),
        image: Some("abstract-fluid.webp"),
        draw: String::new,
    },
    Scene {
        id: "abstract-gradient",
        label: "Soft Spectrum",
        group: "Abstract",
        tint: "34 40 60",
        shadow: "10 12 24",
        accent: "#ffd39b",
        ink: "#f5f5fa",
        base: "#151a2a",
        glass: photo(20, 60),
        image: Some("abstract-gradient.webp"),
        draw: String::new,
    },
    Scene {
        id: "omarchy-tokyo-night",
        label: "Tokyo Night",
        group: "Omarchy",
        tint: "42 24 58",
        shadow: "14 6 24",
        accent: "#f7768e",
        ink: "#f4f1fa",
        base: "#1a1b26",
        glass: photo(10, 80),
        image: Some("omarchy-tokyo-night.webp"),
        draw: String::new,
    },
    Scene {
        id: "omarchy-catppuccin",
        label: "Catppuccin",
        group: "Omarchy",
        tint: "40 28 56",
        shadow: "16 8 28",
        accent: "#cba6f7",
        ink: "#f5effa",
        base: "#1e1e2e",
        glass: photo(10, 100),
        image: Some("omarchy-catppuccin.webp"),
        draw: String::new,
    },
    Scene {
        id: "omarchy-everforest",
        label: "Everforest",
        group: "Omarchy",
        tint: "28 46 38",
        shadow: "10 18 14",
        accent: "#a7c080",
        ink: "#f0f4ea",
        base: "#1e2721",
        glass: photo(10, 75),
        image: Some("omarchy-everforest.webp"),
        draw: String::new,
    },
    Scene {
        id: "omarchy-kanagawa",
        label: "Kanagawa",
        group: "Omarchy",
        tint: "37 48 58",
        shadow: "12 16 20",
        accent: "#d6bc8b",
        ink: "#f4f1e8",
        base: "#1c242a",
        glass: photo(20, 55),
        image: Some("omarchy-kanagawa.webp"),
        draw: String::new,
    },
    Scene {
        id: "omarchy-rose-pine",
        label: "Rosé Pine",
        group: "Omarchy",
        tint: "54 40 58",
        shadow: "18 10 24",
        accent: "#c4a7e7",
        ink: "#f7f1f7",
        base: "#211a26",
        glass: photo(20, 50),
        image: Some("omarchy-rose-pine.webp"),
        draw: String::new,
    },
];

/// Tokens for a custom photo background: a neutral smoky glass.
pub const CUSTOM: Scene = Scene {
    id: "custom",
    label: "Your image",
    group: "Custom",
    tint: "22 22 30",
    shadow: "0 0 6",
    accent: "#a9d1ff",
    ink: "#f6f7fb",
    base: "#15161c",
    glass: photo(15, 60),
    image: None,
    draw: String::new,
};

pub fn get(id: &str) -> Option<&'static Scene> {
    SCENES.iter().find(|s| s.id == id)
}

/// The `scene` value that picks a built-in scene by itself, changing over time.
pub const RANDOM: &str = "random";

/// How often a random background may change, in minutes; 0 means on every visit.
pub const SHUFFLE_MINUTES: &[u32] = &[0, 15, 60, 360, 1440];

/// Whether `group` names a section of built-in scenes (empty means all of them).
pub fn is_group(group: &str) -> bool {
    group.is_empty() || SCENES.iter().any(|s| s.group == group)
}

/// The scenes a random background picks from: one section, or all of them.
fn pool(group: &str) -> Vec<&'static Scene> {
    let all: Vec<_> = SCENES
        .iter()
        .filter(|s| group.is_empty() || s.group == group)
        .collect();
    if all.is_empty() {
        SCENES.iter().collect()
    } else {
        all
    }
}

/// The pool's order for one round, shuffled from the round number.
fn round_order(round: u64, n: usize) -> Vec<usize> {
    let mut rng = Rng::new(round.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5eed);
    let mut order: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        order.swap(i, (rng.next() * (i + 1) as f64) as usize % (i + 1));
    }
    order
}

/// The scene a random background shows at `now_ms` (Unix time in milliseconds).
///
/// Time is cut into slots of `minutes`, and the pool is dealt out in shuffled rounds, so
/// every scene shows once before any repeats, and two slots in a row never match. The same
/// slot gives the same scene on every load. With `minutes` 0 it's a fresh pick each time.
pub fn pick(group: &str, minutes: u32, now_ms: u64) -> &'static Scene {
    let pool = pool(group);
    let n = pool.len();
    if minutes == 0 {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        return pool[(Rng::new(seed).next() * n as f64) as usize % n];
    }
    let slot = now_ms / (u64::from(minutes) * 60_000);
    let (round, pos) = (slot / n as u64, (slot % n as u64) as usize);
    let mut order = round_order(round, n);
    // Don't repeat the last scene of the round before.
    if n > 1 && round > 0 && order[0] == round_order(round - 1, n)[n - 1] {
        order.swap(0, 1);
    }
    pool[order[pos]]
}

/// When the scene picked at `now_ms` gives way to the next one, in Unix milliseconds.
pub fn next_change(minutes: u32, now_ms: u64) -> Option<u64> {
    let len = u64::from(minutes) * 60_000;
    (len > 0).then(|| (now_ms / len + 1) * len)
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

static RENDERED: LazyLock<HashMap<&'static str, String>> = LazyLock::new(|| {
    SCENES
        .iter()
        .map(|s| {
            let markup = match s.image {
                Some(image) => format!(
                    "<img class=\"layer photo\" src=\"/assets/wallpapers/{image}\" alt=\"\">"
                ),
                None => (s.draw)(),
            };
            (s.id, markup)
        })
        .collect()
});

/// The scene's markup, ready to drop into the page.
pub fn markup(id: &str) -> &'static str {
    RENDERED.get(id).map_or("", String::as_str)
}

// --- drawing helpers -------------------------------------------------------------------

const W: f64 = 1600.0;
const H: f64 = 1000.0;

/// xorshift64*: tiny, deterministic, good enough for scattering stars and trees.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next()
    }
}

fn svg_open(class: &str) -> String {
    format!(
        "<svg class=\"{class}\" xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {W} {H}\" \
         preserveAspectRatio=\"xMidYMid slice\" aria-hidden=\"true\" focusable=\"false\">"
    )
}

/// Vertical gradient from `(offset, colour, opacity)` stops.
fn vgrad(id: &str, stops: &[(f64, &str, f64)]) -> String {
    let mut s = format!("<linearGradient id=\"{id}\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\">");
    for (o, c, a) in stops {
        let _ = write!(
            s,
            "<stop offset=\"{o}\" stop-color=\"{c}\" stop-opacity=\"{a}\"/>"
        );
    }
    s.push_str("</linearGradient>");
    s
}

fn rgrad(id: &str, stops: &[(f64, &str, f64)]) -> String {
    let mut s = format!("<radialGradient id=\"{id}\">");
    for (o, c, a) in stops {
        let _ = write!(
            s,
            "<stop offset=\"{o}\" stop-color=\"{c}\" stop-opacity=\"{a}\"/>"
        );
    }
    s.push_str("</radialGradient>");
    s
}

fn blur(id: &str, sd: f64) -> String {
    format!(
        "<filter id=\"{id}\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\">\
         <feGaussianBlur stdDeviation=\"{sd}\"/></filter>"
    )
}

/// A mountain ridgeline by midpoint displacement: `base` is its mean height, `amp` the
/// first displacement, `rough` how quickly detail shrinks (0.5 = smooth, 0.65 = craggy).
fn ridge_points(rng: &mut Rng, base: f64, amp: f64, rough: f64, depth: u32) -> Vec<(f64, f64)> {
    let n = 1usize << depth;
    let mut ys = vec![0.0; n + 1];
    ys[0] = base + rng.range(-amp, amp) * 0.5;
    ys[n] = base + rng.range(-amp, amp) * 0.5;
    let mut step = n;
    let mut a = amp;
    while step > 1 {
        let half = step / 2;
        let mut i = half;
        while i < n {
            ys[i] = (ys[i - half] + ys[i + half]) / 2.0 + rng.range(-a, a);
            i += step;
        }
        a *= rough;
        step = half;
    }
    // A little past both edges so wide screens never show a seam.
    let x0 = -20.0;
    let span = W + 40.0;
    ys.into_iter()
        .enumerate()
        .map(|(i, y)| (x0 + span * i as f64 / n as f64, y))
        .collect()
}

fn fill_below(points: &[(f64, f64)]) -> String {
    let mut d = format!("M{:.0},{H}", points[0].0);
    for (x, y) in points {
        let _ = write!(d, "L{x:.1},{y:.1}");
    }
    let _ = write!(d, "L{:.0},{H}Z", points[points.len() - 1].0);
    d
}

fn height_at(points: &[(f64, f64)], x: f64) -> f64 {
    let i = points
        .partition_point(|p| p.0 < x)
        .clamp(1, points.len() - 1);
    let (x0, y0) = points[i - 1];
    let (x1, y1) = points[i];
    y0 + (y1 - y0) * ((x - x0) / (x1 - x0)).clamp(0.0, 1.0)
}

/// A conifer: a narrow trunk tip and tiers of drooping branches, as one path.
fn pine(d: &mut String, rng: &mut Rng, x: f64, ground: f64, h: f64) {
    let w = h * rng.range(0.22, 0.3);
    let tiers = 4;
    let top = ground - h;
    let _ = write!(d, "M{x:.1},{top:.1}");
    // right side going down, left side coming back up
    for t in 1..=tiers {
        let f = t as f64 / tiers as f64;
        let y = top + h * 0.9 * f;
        let half = w * 0.5 * f;
        let _ = write!(
            d,
            "L{:.1},{:.1}L{:.1},{:.1}",
            x + half,
            y,
            x + half * 0.45,
            y - h * 0.04
        );
    }
    let _ = write!(
        d,
        "L{:.1},{ground:.1}L{:.1},{ground:.1}",
        x + w * 0.06,
        x - w * 0.06
    );
    for t in (1..=tiers).rev() {
        let f = t as f64 / tiers as f64;
        let y = top + h * 0.9 * f;
        let half = w * 0.5 * f;
        let _ = write!(
            d,
            "L{:.1},{:.1}L{:.1},{:.1}",
            x - half * 0.45,
            y - h * 0.04,
            x - half,
            y
        );
    }
    d.push('Z');
}

/// A ridge with a band of conifers standing on it.
fn forest(rng: &mut Rng, base: f64, amp: f64, tree_h: (f64, f64), spacing: f64) -> String {
    let pts = ridge_points(rng, base, amp, 0.52, 6);
    let mut d = fill_below(&pts);
    let mut x = -10.0;
    while x < W + 10.0 {
        let h = rng.range(tree_h.0, tree_h.1);
        pine(&mut d, rng, x, height_at(&pts, x) + 6.0, h);
        x += spacing * rng.range(0.45, 1.25);
    }
    d
}

fn stars(rng: &mut Rng, count: usize, max_y: f64) -> String {
    let mut s = String::from("<g fill=\"#fff\">");
    for _ in 0..count {
        let x = rng.range(0.0, W);
        let y = rng.range(0.0, max_y) * rng.range(0.4, 1.0); // denser near the top
        let r = if rng.next() > 0.93 {
            rng.range(1.2, 1.9)
        } else {
            rng.range(0.35, 1.0)
        };
        let o = rng.range(0.25, 0.95);
        let _ = write!(
            s,
            "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"{r:.2}\" opacity=\"{o:.2}\"/>"
        );
    }
    s.push_str("</g>");
    s
}

/// A smooth rolling line (sum of sines), for waves and dunes.
fn rolling(rng: &mut Rng, base: f64, waves: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let phases: Vec<f64> = waves
        .iter()
        .map(|_| rng.range(0.0, std::f64::consts::TAU))
        .collect();
    (0..=160)
        .map(|i| {
            let x = -20.0 + (W + 40.0) * i as f64 / 160.0;
            let y = base
                + waves
                    .iter()
                    .zip(&phases)
                    .map(|((amp, len), ph)| amp * (x / len * std::f64::consts::TAU + ph).sin())
                    .sum::<f64>();
            (x, y)
        })
        .collect()
}

fn stroke_line(points: &[(f64, f64)]) -> String {
    let mut d = String::new();
    for (i, (x, y)) in points.iter().enumerate() {
        let _ = write!(d, "{}{x:.1},{y:.1}", if i == 0 { 'M' } else { 'L' });
    }
    d
}

// --- the scenes ------------------------------------------------------------------------

/// Layered plum ridges under a low apricot sun.
fn dusk() -> String {
    let mut rng = Rng::new(0x0d05_c0de);
    let mut s = svg_open("layer");
    s.push_str("<defs>");
    s.push_str(&vgrad(
        "dk-sky",
        &[
            (0.0, "#141130", 1.0),
            (0.32, "#33204f", 1.0),
            (0.52, "#7a3a63", 1.0),
            (0.66, "#d0686e", 1.0),
            (0.76, "#f3a47e", 1.0),
            (0.86, "#f8c99a", 1.0),
        ],
    ));
    s.push_str(&rgrad(
        "dk-sun",
        &[
            (0.0, "#fff4dc", 1.0),
            (0.7, "#ffd9a8", 1.0),
            (1.0, "#ffc38f", 1.0),
        ],
    ));
    s.push_str(&rgrad(
        "dk-glow",
        &[
            (0.0, "#ffcf9c", 0.75),
            (0.35, "#ff9d84", 0.32),
            (1.0, "#ff8a7a", 0.0),
        ],
    ));
    s.push_str(&vgrad(
        "dk-mist",
        &[
            (0.0, "#f6b89a", 0.0),
            (0.6, "#f2a998", 0.28),
            (1.0, "#f2a998", 0.0),
        ],
    ));
    s.push_str(&blur("dk-soft", 6.0));
    s.push_str("</defs>");
    let _ = write!(
        s,
        "<rect width=\"{W}\" height=\"{H}\" fill=\"url(#dk-sky)\"/>"
    );
    s.push_str(&stars(&mut rng, 60, 300.0).replace("<g ", "<g opacity=\".55\" "));
    s.push_str("<circle cx=\"1060\" cy=\"640\" r=\"520\" fill=\"url(#dk-glow)\"/>");
    s.push_str("<circle cx=\"1060\" cy=\"618\" r=\"92\" fill=\"url(#dk-sun)\"/>");
    // long thin clouds catching the light
    s.push_str("<g filter=\"url(#dk-soft)\" fill=\"#ffb89a\">");
    for (cx, cy, rx, o) in [
        (420.0, 430.0, 340.0, 0.30),
        (1250.0, 470.0, 280.0, 0.26),
        (820.0, 380.0, 220.0, 0.18),
        (1480.0, 360.0, 160.0, 0.16),
        (180.0, 520.0, 200.0, 0.22),
    ] {
        let _ = write!(
            s,
            "<ellipse cx=\"{cx}\" cy=\"{cy}\" rx=\"{rx}\" ry=\"{:.1}\" opacity=\"{o}\"/>",
            rng.range(5.0, 9.0)
        );
    }
    s.push_str("</g>");
    let layers = [
        (560.0, 120.0, 0.6, "#b15a76", 0.55),
        (610.0, 110.0, 0.58, "#8a3f69", 0.85),
        (680.0, 95.0, 0.56, "#5e2a58", 1.0),
        (760.0, 85.0, 0.55, "#3a1a43", 1.0),
        (850.0, 70.0, 0.53, "#1f0f2b", 1.0),
        (940.0, 50.0, 0.5, "#120818", 1.0),
    ];
    for (i, (base, amp, rough, color, op)) in layers.into_iter().enumerate() {
        let pts = ridge_points(&mut rng, base, amp, rough, 7);
        let _ = write!(
            s,
            "<path d=\"{}\" fill=\"{color}\" opacity=\"{op}\"/>",
            fill_below(&pts)
        );
        if i < 3 {
            let _ = write!(
                s,
                "<rect x=\"0\" y=\"{:.0}\" width=\"{W}\" height=\"120\" fill=\"url(#dk-mist)\"/>",
                base - 10.0
            );
        }
    }
    s.push_str("</svg>");
    s
}

/// Green and violet curtains over a spruce ridge and a still lake.
fn aurora() -> String {
    let mut rng = Rng::new(0xa0_7a);
    let mut sky = svg_open("layer");
    sky.push_str("<defs>");
    sky.push_str(&vgrad(
        "au-sky",
        &[
            (0.0, "#02060f", 1.0),
            (0.45, "#081829", 1.0),
            (0.72, "#0e2c40", 1.0),
            (1.0, "#123a4c", 1.0),
        ],
    ));
    sky.push_str("</defs>");
    let _ = write!(
        sky,
        "<rect width=\"{W}\" height=\"{H}\" fill=\"url(#au-sky)\"/>"
    );
    sky.push_str(&stars(&mut rng, 170, 640.0));
    sky.push_str("</svg>");

    // Curtains: a bright lower hem that fades upward, softly blurred.
    let mut curtains = svg_open("layer");
    curtains.push_str("<defs>");
    curtains.push_str(&vgrad(
        "au-c1",
        &[
            (0.0, "#8a6cff", 0.0),
            (0.35, "#7d66ff", 0.35),
            (0.7, "#45e3a6", 0.75),
            (0.92, "#c4ffe6", 0.9),
            (1.0, "#c4ffe6", 0.0),
        ],
    ));
    curtains.push_str(&vgrad(
        "au-c2",
        &[
            (0.0, "#3fd6c8", 0.0),
            (0.5, "#33d69c", 0.55),
            (0.9, "#a8ffd0", 0.8),
            (1.0, "#a8ffd0", 0.0),
        ],
    ));
    curtains.push_str(&blur("au-soft", 16.0));
    curtains.push_str("</defs><g filter=\"url(#au-soft)\">");
    for (grad, hem, height, sway, op) in [
        ("au-c1", 470.0, 360.0, 90.0, 0.85),
        ("au-c2", 400.0, 260.0, 70.0, 0.65),
        ("au-c1", 540.0, 220.0, 60.0, 0.45),
    ] {
        let hem_line = rolling(
            &mut rng,
            hem,
            &[(sway, 1700.0), (sway * 0.35, 520.0), (14.0, 140.0)],
        );
        // the top edge follows the hem, raised and with its own ragged rays
        let mut d = String::new();
        for (i, (x, y)) in hem_line.iter().enumerate() {
            let _ = write!(
                d,
                "{}{x:.1},{:.1}",
                if i == 0 { 'M' } else { 'L' },
                y - height - rng.range(0.0, 60.0)
            );
        }
        for (x, y) in hem_line.iter().rev() {
            let _ = write!(d, "L{x:.1},{y:.1}");
        }
        d.push('Z');
        let _ = write!(
            curtains,
            "<path d=\"{d}\" fill=\"url(#{grad})\" opacity=\"{op}\"/>"
        );
    }
    curtains.push_str("</g></svg>");
    // the same curtains, flipped and dimmed, as a reflection in the lake
    let reflection = curtains
        .replacen("class=\"layer\"", "class=\"layer reflect\"", 1)
        .replace("au-c1", "au-r1")
        .replace("au-c2", "au-r2")
        .replace("au-soft", "au-rsoft");

    let mut land = svg_open("layer");
    land.push_str("<defs>");
    land.push_str(&vgrad(
        "au-lake",
        &[
            (0.0, "#0b2433", 0.0),
            (0.3, "#06151f", 0.45),
            (1.0, "#02080d", 0.95),
        ],
    ));
    land.push_str("</defs>");
    let far = ridge_points(&mut rng, 690.0, 70.0, 0.55, 7);
    let _ = write!(land, "<path d=\"{}\" fill=\"#0a1b29\"/>", fill_below(&far));
    let _ = write!(
        land,
        "<path d=\"{}\" fill=\"#061019\"/>",
        forest(&mut rng, 760.0, 26.0, (30.0, 70.0), 15.0)
    );
    let _ = write!(
        land,
        "<rect y=\"800\" width=\"{W}\" height=\"200\" fill=\"url(#au-lake)\"/>"
    );
    let _ = write!(
        land,
        "<path d=\"{}\" fill=\"#02070c\"/>",
        forest(&mut rng, 900.0, 34.0, (60.0, 140.0), 22.0)
    );
    land.push_str("</svg>");

    format!(
        "{sky}<div class=\"layer drift drift-a\">{curtains}</div>\
         <div class=\"layer mirror\"><div class=\"layer drift drift-a\">{reflection}</div></div>{land}"
    )
}

/// Moonlit swell rolling in toward the shore.
fn tide() -> String {
    let mut rng = Rng::new(0x71de);
    let mut s = svg_open("layer");
    s.push_str("<defs>");
    s.push_str(&vgrad(
        "td-sky",
        &[
            (0.0, "#061426", 1.0),
            (0.3, "#0f2d4a", 1.0),
            (0.52, "#2b5c7a", 1.0),
            (0.58, "#5d8ca4", 1.0),
        ],
    ));
    s.push_str(&rgrad(
        "td-halo",
        &[
            (0.0, "#f6eedb", 0.55),
            (0.3, "#cfe2ea", 0.18),
            (1.0, "#cfe2ea", 0.0),
        ],
    ));
    s.push_str(&vgrad(
        "td-path",
        &[(0.0, "#f3ead3", 0.7), (1.0, "#f3ead3", 0.0)],
    ));
    s.push_str(&blur("td-soft", 3.0));
    s.push_str("</defs>");
    let _ = write!(
        s,
        "<rect width=\"{W}\" height=\"{H}\" fill=\"url(#td-sky)\"/>"
    );
    s.push_str(&stars(&mut rng, 90, 420.0));
    s.push_str("<circle cx=\"1180\" cy=\"250\" r=\"260\" fill=\"url(#td-halo)\"/>");
    s.push_str("<circle cx=\"1180\" cy=\"250\" r=\"44\" fill=\"#f5eedc\"/>");
    // a far headland
    let head = ridge_points(&mut rng, 572.0, 30.0, 0.5, 6);
    let head: Vec<_> = head
        .into_iter()
        .map(|(x, y)| {
            (
                x,
                if x < 520.0 {
                    y - (520.0 - x) * 0.08
                } else {
                    590.0
                },
            )
        })
        .collect();
    let _ = write!(s, "<path d=\"{}\" fill=\"#173a52\"/>", fill_below(&head));
    let _ = write!(
        s,
        "<rect y=\"584\" width=\"{W}\" height=\"416\" fill=\"#1d4a66\"/>"
    );
    // the moon's path on the water
    s.push_str("<g filter=\"url(#td-soft)\" fill=\"url(#td-path)\">");
    let mut y = 592.0;
    while y < 900.0 {
        let w = rng.range(20.0, 70.0) * (1.0 + (y - 590.0) / 160.0);
        let x = 1180.0 + rng.range(-30.0, 30.0) * (y - 560.0) / 120.0;
        let _ = write!(
            s,
            "<rect x=\"{:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{:.1}\" rx=\"2\" opacity=\"{:.2}\"/>",
            x - w / 2.0,
            rng.range(1.5, 3.5),
            (1.0 - (y - 590.0) / 340.0).max(0.1)
        );
        y += rng.range(5.0, 12.0);
    }
    s.push_str("</g>");
    let swells = [
        (640.0, "#174560", 6.0),
        (700.0, "#123b55", 10.0),
        (770.0, "#0e314a", 16.0),
        (850.0, "#0a263b", 22.0),
        (940.0, "#061a2b", 28.0),
    ];
    for (base, color, amp) in swells {
        let pts = rolling(
            &mut rng,
            base,
            &[(amp, 900.0), (amp * 0.5, 260.0), (amp * 0.15, 70.0)],
        );
        let _ = write!(s, "<path d=\"{}\" fill=\"{color}\"/>", fill_below(&pts));
        let crest: Vec<_> = pts.iter().map(|(x, y)| (*x, y + 1.0)).collect();
        let _ = write!(
            s,
            "<path d=\"{}\" fill=\"none\" stroke=\"#bfe0ee\" stroke-width=\"1.2\" opacity=\"{:.2}\"/>",
            stroke_line(&crest),
            0.12 + amp / 160.0
        );
    }
    s.push_str("</svg>");
    s
}

/// Ranks of pines fading into morning mist.
fn grove() -> String {
    let mut rng = Rng::new(0x6007e);
    let mut s = svg_open("layer");
    s.push_str("<defs>");
    s.push_str(&vgrad(
        "gr-sky",
        &[
            (0.0, "#10241f", 1.0),
            (0.35, "#2a4a3f", 1.0),
            (0.62, "#6f8f7a", 1.0),
            (0.8, "#94ae95", 1.0),
        ],
    ));
    s.push_str(&rgrad(
        "gr-sun",
        &[
            (0.0, "#fbefc4", 0.85),
            (0.25, "#f2df9c", 0.35),
            (1.0, "#e6d38c", 0.0),
        ],
    ));
    s.push_str(&vgrad(
        "gr-mist",
        &[
            (0.0, "#c9dac4", 0.0),
            (0.55, "#c9dac4", 0.38),
            (1.0, "#c9dac4", 0.0),
        ],
    ));
    s.push_str("</defs>");
    let _ = write!(
        s,
        "<rect width=\"{W}\" height=\"{H}\" fill=\"url(#gr-sky)\"/>"
    );
    s.push_str("<circle cx=\"380\" cy=\"330\" r=\"420\" fill=\"url(#gr-sun)\"/>");
    // sunbeams through the canopy
    s.push_str("<g fill=\"#f6e7b0\" opacity=\".07\">");
    for i in 0..6 {
        let a = 380.0 + i as f64 * 120.0;
        let _ = write!(
            s,
            "<path d=\"M380,330L{:.0},{H}L{:.0},{H}Z\"/>",
            a,
            a + 60.0
        );
    }
    s.push_str("</g>");
    let ranks = [
        (520.0, "#5f7f6c", (40.0, 80.0), 16.0),
        (600.0, "#476a58", (50.0, 100.0), 20.0),
        (690.0, "#2f5042", (70.0, 140.0), 26.0),
        (790.0, "#1d372d", (90.0, 190.0), 34.0),
        (910.0, "#0c1c17", (140.0, 280.0), 52.0),
    ];
    for (i, (base, color, h, spacing)) in ranks.into_iter().enumerate() {
        let _ = write!(
            s,
            "<path d=\"{}\" fill=\"{color}\"/>",
            forest(&mut rng, base, 28.0, h, spacing)
        );
        if i < 4 {
            let _ = write!(
                s,
                "<rect y=\"{:.0}\" width=\"{W}\" height=\"150\" fill=\"url(#gr-mist)\"/>",
                base - 40.0
            );
        }
    }
    s.push_str("</svg>");
    s
}

/// Rim-lit dunes under a crescent moon and a furnace-red horizon.
fn ember() -> String {
    let mut rng = Rng::new(0xe3b3);
    let mut s = svg_open("layer");
    s.push_str("<defs>");
    s.push_str(&vgrad(
        "em-sky",
        &[
            (0.0, "#0c0510", 1.0),
            (0.4, "#260b1c", 1.0),
            (0.6, "#5c1524", 1.0),
            (0.7, "#a33326", 1.0),
            (0.76, "#e0672f", 1.0),
            (0.8, "#ffaa5a", 1.0),
        ],
    ));
    s.push_str(
        "<mask id=\"em-crescent\"><rect width=\"1600\" height=\"1000\" fill=\"#fff\"/>\
         <circle cx=\"1262\" cy=\"182\" r=\"58\" fill=\"#000\"/></mask>",
    );
    s.push_str(&rgrad(
        "em-moonglow",
        &[(0.0, "#ffd9b0", 0.35), (1.0, "#ffd9b0", 0.0)],
    ));
    s.push_str("</defs>");
    let _ = write!(
        s,
        "<rect width=\"{W}\" height=\"{H}\" fill=\"url(#em-sky)\"/>"
    );
    s.push_str(&stars(&mut rng, 110, 480.0));
    s.push_str("<circle cx=\"1240\" cy=\"200\" r=\"180\" fill=\"url(#em-moonglow)\"/>");
    s.push_str(
        "<circle cx=\"1240\" cy=\"200\" r=\"60\" fill=\"#ffe7c8\" mask=\"url(#em-crescent)\"/>",
    );
    let dunes = [
        (790.0, "#5a1a22", 30.0, 1500.0),
        (830.0, "#3e121b", 44.0, 1100.0),
        (885.0, "#2a0c14", 56.0, 1300.0),
        (950.0, "#16060c", 60.0, 1700.0),
    ];
    for (base, color, amp, len) in dunes {
        let pts = rolling(&mut rng, base, &[(amp, len), (amp * 0.4, len * 0.37)]);
        let _ = write!(s, "<path d=\"{}\" fill=\"{color}\"/>", fill_below(&pts));
        let _ = write!(
            s,
            "<path d=\"{}\" fill=\"none\" stroke=\"#ff9152\" stroke-width=\"1.4\" opacity=\".45\"/>",
            stroke_line(&pts)
        );
    }
    s.push_str("</svg>");
    s
}

/// Abstract: large soft fields of colour drifting past each other.
fn bloom() -> String {
    let fields = [
        ("b1", "#ff3d7f", 14.0, 20.0, 50.0),
        ("b2", "#ffae3b", 78.0, 14.0, 40.0),
        ("b3", "#3d6bff", 84.0, 82.0, 52.0),
        ("b4", "#8a2cff", 26.0, 86.0, 48.0),
        ("b5", "#14d6c0", 56.0, 52.0, 26.0),
    ];
    let mut s = String::from("<div class=\"layer bloom-base\"></div>");
    for (class, color, x, y, size) in fields {
        let _ = write!(
            s,
            "<div class=\"bloom-field {class}\" style=\"--c:{color};--x:{x}%;--y:{y}%;--s:{size}\"></div>"
        );
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_vector_scene_renders_deterministically() {
        for scene in SCENES.iter().filter(|s| s.image.is_none()) {
            let a = (scene.draw)();
            assert!(a.len() > 200, "{} is empty", scene.id);
            assert_eq!(a, (scene.draw)(), "{} is not deterministic", scene.id);
        }
    }

    #[test]
    fn every_image_wallpaper_is_bundled() {
        let wallpapers = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("static/wallpapers");
        for scene in SCENES.iter().filter(|s| s.image.is_some()) {
            let image = scene.image.unwrap();
            assert!(wallpapers.join(image).is_file(), "{} is missing", scene.id);
            assert!(
                markup(scene.id).contains(image),
                "{} has no image markup",
                scene.id
            );
        }
    }

    #[test]
    fn scene_ids_are_unique() {
        let mut ids = std::collections::HashSet::new();
        assert!(SCENES.iter().all(|s| ids.insert(s.id)));
        assert!(get(RANDOM).is_none());
    }

    #[test]
    fn random_scenes_deal_every_scene_and_never_repeat_back_to_back() {
        let hour = 60 * 60_000;
        for group in ["", "Vector", "Paintings"] {
            let n = pool(group).len();
            let picks: Vec<&str> = (0..n as u64 * 6)
                .map(|slot| pick(group, 60, slot * hour + 5).id)
                .collect();
            assert!(picks.windows(2).all(|w| w[0] != w[1]), "{group:?} repeats");
            for round in picks.chunks(n) {
                assert_eq!(
                    round.iter().collect::<std::collections::HashSet<_>>().len(),
                    n,
                    "{group:?} skips a scene"
                );
            }
            assert!(
                picks
                    .iter()
                    .all(|id| group.is_empty() || get(id).unwrap().group == group)
            );
        }
        // The same slot gives the same scene; the change comes at the slot's end.
        assert_eq!(pick("", 15, 1_000).id, pick("", 15, 899_999).id);
        assert_eq!(next_change(15, 1_000), Some(900_000));
        assert_eq!(next_change(0, 1_000), None);
        assert!(is_group("Nature") && is_group("") && !is_group("Nowhere"));
    }

    #[test]
    fn ridge_spans_the_width() {
        let pts = ridge_points(&mut Rng::new(1), 500.0, 100.0, 0.55, 5);
        assert_eq!(pts.len(), 33);
        assert!(pts[0].0 < 0.0 && pts[32].0 > W);
    }
}
