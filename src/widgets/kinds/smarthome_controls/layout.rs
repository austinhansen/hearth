//! The custom card layout of the smart home controls widget (`customLayout`), ported from
//! Homarr's widgets/src/smart-home/controls/custom-layout/schema.ts (version 1).
//!
//! Cards sit on a 12 × 12 grid over the widget; each card holds elements that show an entity
//! in one of several views. [`validate`] checks a layout as Homarr's zod schema does when the
//! options are saved, with messages that say where the mistake is. [`parse`] reads a stored
//! layout without ever failing, as Homarr's `parseSmartHomeLayout` does: broken cards,
//! elements and templates are dropped one by one.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub const VERSION: i64 = 1;
pub const COLUMNS: i64 = 12;
pub const ROWS: i64 = 12;
pub const MAX_CARDS: usize = 40;
pub const MAX_ELEMENTS: usize = 40;
pub const MAX_TEMPLATES: usize = 20;
/// Comparison values in rules and conditions.
pub const COMPARISON_MAX: usize = 64;
/// The largest factor a value can be multiplied by.
pub const FACTOR_MAX: f64 = 1_000_000.0;
/// Card titles and element labels.
pub const MAX_TEXT: usize = 80;
pub const MAX_RULES: usize = 6;
pub const MAX_EXTRA_ENTITIES: usize = 12;
/// Entities the live selection takes per widget.
pub const MAX_LIVE_ENTITIES: usize = 200;

pub const VIEWS: &[&str] = &[
    "control", "tile", "slider", "pill", "button", "camera", "value", "group", "chip", "row",
    "graph", "status", "battery", "progress", "heading", "divider", "spacer",
];
pub const PARTS: &[&str] = &[
    "icon",
    "cover",
    "artist",
    "progress",
    "skip",
    "volume",
    "power",
    "stepper",
    "modes",
    "currentTemperature",
    "status",
];
/// Palette colors: the board's primary and secondary color, then named hues.
pub const COLORS: &[&str] = &[
    "primary",
    "secondary",
    "red",
    "orange",
    "yellow",
    "green",
    "teal",
    "blue",
    "violet",
    "pink",
    "gray",
];
pub const CARD_COLORS: &[&str] = &["state", "accent"];
pub const OPERATORS: &[&str] = &["gt", "lt", "eq", "ne"];
pub const AGGREGATES: &[&str] = &["sum", "avg", "min", "max", "on"];
pub const ALIGNS: &[&str] = &["start", "center", "end"];
/// History windows a graph can show, in hours.
pub const GRAPH_RANGES: &[i64] = &[1, 6, 24, 168];
/// The history window of a graph without its own.
pub const DEFAULT_GRAPH_RANGE: i64 = 24;

// --- the typed layout ------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub op: String,
    pub value: String,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Condition {
    pub op: String,
    pub value: String,
    /// Another entity whose state decides; without it, the element's own entity does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    /// While hidden, rows that hold only hidden elements shrink away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapse: Option<bool>,
}

/// Everything about an element except where it is and which entity it shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementOptions {
    pub view: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_label: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_icon: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules: Option<Vec<Rule>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<Condition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aggregate: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_min_max: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factor: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub w: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Element {
    pub id: String,
    /// The integration the entity comes from. Hearth reads an empty source as the widget's
    /// own integration, so hand-written layouts need not name it.
    pub source: String,
    /// Empty for static elements (heading, divider, spacer).
    pub entity_id: String,
    #[serde(flatten)]
    pub options: ElementOptions,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    pub elements: Vec<Element>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    pub domain: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateElement {
    #[serde(rename = "match")]
    pub matches: Match,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding: Option<String>,
    #[serde(flatten)]
    pub options: ElementOptions,
}

/// A card saved for reuse: elements name the kind of entity they showed, not the entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    pub id: String,
    pub name: String,
    pub w: i64,
    pub h: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    pub elements: Vec<TemplateElement>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layout {
    pub version: i64,
    pub cards: Vec<Card>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub templates: Option<Vec<Template>>,
}

impl Default for Layout {
    fn default() -> Self {
        Layout {
            version: VERSION,
            cards: Vec::new(),
            templates: None,
        }
    }
}

/// The empty layout, as stored by default.
pub fn empty() -> Value {
    json!({ "version": VERSION, "cards": [] })
}

// --- checking fields -------------------------------------------------------------------------

type Obj = Map<String, Value>;
type Check = Result<(), String>;

/// A field that is set; `null` counts as not set.
fn field<'a>(o: &'a Obj, k: &str) -> Option<&'a Value> {
    o.get(k).filter(|v| !v.is_null())
}

fn need<'a>(o: &'a Obj, k: &str) -> Result<&'a Value, String> {
    field(o, k).ok_or_else(|| format!("{k} is missing"))
}

/// Text length as JavaScript counts it, so limits match Homarr's.
fn length(s: &str) -> usize {
    s.encode_utf16().count()
}

fn check_text(v: &Value, k: &str, min: usize, max: usize) -> Check {
    let s = v.as_str().ok_or_else(|| format!("{k} must be text"))?;
    let n = length(s);
    if n < min {
        return Err(format!("{k} can't be empty"));
    }
    if n > max {
        return Err(format!("{k} is longer than {max} characters"));
    }
    Ok(())
}

fn text(o: &Obj, k: &str, min: usize, max: usize, required: bool) -> Check {
    match field(o, k) {
        Some(v) => check_text(v, k, min, max),
        None if required => Err(format!("{k} is missing")),
        None => Ok(()),
    }
}

fn boolean(o: &Obj, k: &str) -> Check {
    match field(o, k) {
        Some(v) if !v.is_boolean() => Err(format!("{k} must be true or false")),
        _ => Ok(()),
    }
}

fn int(o: &Obj, k: &str, min: i64, max: i64, required: bool) -> Check {
    let Some(v) = field(o, k) else {
        return if required {
            Err(format!("{k} is missing"))
        } else {
            Ok(())
        };
    };
    match v.as_i64() {
        Some(n) if (min..=max).contains(&n) => Ok(()),
        _ => Err(format!("{k} must be a whole number from {min} to {max}")),
    }
}

fn number(o: &Obj, k: &str) -> Result<Option<f64>, String> {
    match field(o, k) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| format!("{k} must be a number")),
    }
}

fn one_of(v: &Value, k: &str, allowed: &[&str]) -> Check {
    match v.as_str() {
        Some(s) if allowed.contains(&s) => Ok(()),
        _ => Err(format!("{k} must be one of: {}", allowed.join(", "))),
    }
}

fn choice(o: &Obj, k: &str, allowed: &[&str], required: bool) -> Check {
    match field(o, k) {
        Some(v) => one_of(v, k, allowed),
        None if required => Err(format!("{k} is missing")),
        None => Ok(()),
    }
}

/// `#rrggbb`, or `#rrggbbaa` for a see-through color.
fn is_hex_color(s: &str) -> bool {
    s.strip_prefix('#')
        .is_some_and(|h| (h.len() == 6 || h.len() == 8) && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn check_color(v: &Value, k: &str, neutral: bool) -> Check {
    match v.as_str() {
        Some(s) if COLORS.contains(&s) || is_hex_color(s) || (neutral && s == "neutral") => Ok(()),
        _ => Err(format!(
            "{k} must be {}one of {} or a color such as #3b82f6",
            if neutral { "neutral, " } else { "" },
            COLORS.join(", ")
        )),
    }
}

fn color(o: &Obj, k: &str) -> Check {
    field(o, k).map_or(Ok(()), |v| check_color(v, k, false))
}

/// A Tabler icon name such as "bolt" or "air-conditioning".
fn is_icon_name(s: &str) -> bool {
    length(s) <= 64
        && !s.is_empty()
        && s.split('-').all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

fn list<'a>(o: &'a Obj, k: &str, max: usize) -> Result<&'a [Value], String> {
    let Some(v) = field(o, k) else {
        return Ok(&[]);
    };
    let a = v.as_array().ok_or_else(|| format!("{k} must be a list"))?;
    if a.len() > max {
        return Err(format!("{k} has {} entries; the most is {max}", a.len()));
    }
    Ok(a)
}

fn object<'a>(v: &'a Value, what: &str) -> Result<&'a Obj, String> {
    v.as_object()
        .ok_or_else(|| format!("{what} must be an object"))
}

fn check_comparison(o: &Obj, k: &str) -> Check {
    choice(o, "op", OPERATORS, true).map_err(|e| format!("{k}.{e}"))?;
    text(o, "value", 0, COMPARISON_MAX, true).map_err(|e| format!("{k}.{e}"))
}

/// The fields every element and template element share (Homarr's elementOptionsSchema).
fn check_options(o: &Obj) -> Check {
    choice(o, "view", VIEWS, true)?;
    if let Some(v) = field(o, "accent") {
        check_color(v, "accent", true)?;
    }
    text(o, "label", 0, MAX_TEXT, false)?;
    for k in ["hideLabel", "hideIcon", "readOnly", "showMinMax", "live"] {
        boolean(o, k)?;
    }
    if let Some(v) = field(o, "icon") {
        let ok = v.as_str().is_some_and(is_icon_name);
        if !ok {
            return Err(
                "icon must be an icon name in lowercase words joined by dashes, such as air-conditioning".into(),
            );
        }
    }
    for (i, r) in list(o, "rules", MAX_RULES)?.iter().enumerate() {
        let k = format!("rules[{}]", i + 1);
        let r = object(r, &k)?;
        check_comparison(r, &k)?;
        let c = need(r, "color").map_err(|e| format!("{k}.{e}"))?;
        check_color(c, &format!("{k}.color"), false)?;
    }
    if let Some(c) = field(o, "condition") {
        let c = object(c, "condition")?;
        check_comparison(c, "condition")?;
        text(c, "entityId", 1, 255, false).map_err(|e| format!("condition.{e}"))?;
        boolean(c, "collapse").map_err(|e| format!("condition.{e}"))?;
    }
    for (i, id) in list(o, "entityIds", MAX_EXTRA_ENTITIES)?.iter().enumerate() {
        check_text(id, &format!("entityIds[{}]", i + 1), 1, 255)?;
    }
    choice(o, "aggregate", AGGREGATES, false)?;
    if let Some(v) = field(o, "range")
        && !v.as_i64().is_some_and(|n| GRAPH_RANGES.contains(&n))
    {
        return Err("range must be 1, 6, 24 or 168 (hours)".into());
    }
    number(o, "scaleMin")?;
    number(o, "scaleMax")?;
    for (i, p) in list(o, "hide", PARTS.len())?.iter().enumerate() {
        one_of(p, &format!("hide[{}]", i + 1), PARTS)?;
    }
    choice(o, "align", ALIGNS, false)?;
    int(o, "decimals", 0, 3, false)?;
    text(o, "unit", 0, 12, false)?;
    if let Some(f) = number(o, "factor")?
        && !(f > 0.0 && f <= FACTOR_MAX)
    {
        return Err("factor must be more than 0 and at most 1000000".into());
    }
    int(o, "x", 0, COLUMNS - 1, false)?;
    int(o, "y", 0, ROWS - 1, false)?;
    int(o, "w", 1, COLUMNS, false)?;
    int(o, "h", 1, ROWS, false)?;
    Ok(())
}

fn typed<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| e.to_string())
}

/// One element of a card (Homarr's elementSchema).
pub fn check_element(v: &Value) -> Result<Element, String> {
    let o = object(v, "An element")?;
    text(o, "id", 1, 64, true)?;
    check_options(o)?;
    text(o, "source", 0, 64, true)?;
    text(o, "entityId", 0, 255, true)?;
    typed(v)
}

/// A card's own fields, without its elements (Homarr's cardSchema).
fn check_card_fields(o: &Obj) -> Check {
    text(o, "id", 1, 64, true)?;
    int(o, "x", 0, COLUMNS - 1, true)?;
    int(o, "y", 0, ROWS - 1, true)?;
    int(o, "w", 1, COLUMNS, true)?;
    int(o, "h", 1, ROWS, true)?;
    text(o, "title", 0, MAX_TEXT, false)?;
    choice(o, "colors", CARD_COLORS, false)?;
    color(o, "accent")?;
    boolean(o, "readOnly")
}

/// The card with the given (already checked) elements in place of its own.
fn card_with(o: &Obj, elements: Vec<Element>) -> Result<Card, String> {
    let mut shell = o.clone();
    shell.insert("elements".into(), json!([]));
    let mut card: Card = typed(&Value::Object(shell))?;
    card.elements = elements;
    Ok(card)
}

fn check_template_element(v: &Value) -> Result<TemplateElement, String> {
    let o = object(v, "A template element")?;
    check_options(o)?;
    let m = object(need(o, "match")?, "match")?;
    text(m, "domain", 0, 64, true).map_err(|e| format!("match.{e}"))?;
    text(m, "deviceClass", 0, 64, false).map_err(|e| format!("match.{e}"))?;
    text(m, "name", 0, 120, false).map_err(|e| format!("match.{e}"))?;
    text(o, "binding", 0, 16, false)?;
    typed(v)
}

/// A saved card template (Homarr's templateSchema).
pub fn check_template(v: &Value) -> Result<Template, String> {
    let o = object(v, "A template")?;
    text(o, "id", 1, 64, true)?;
    text(o, "name", 1, 80, true)?;
    int(o, "w", 1, COLUMNS, true)?;
    int(o, "h", 1, ROWS, true)?;
    choice(o, "colors", CARD_COLORS, false)?;
    color(o, "accent")?;
    boolean(o, "readOnly")?;
    let raw = need(o, "elements")?
        .as_array()
        .ok_or("elements must be a list")?;
    if raw.len() > MAX_ELEMENTS {
        return Err(format!(
            "elements has {} entries; the most is {MAX_ELEMENTS}",
            raw.len()
        ));
    }
    for (i, e) in raw.iter().enumerate() {
        check_template_element(e).map_err(|err| format!("element {}: {err}", i + 1))?;
    }
    typed(v)
}

/// How a card is named in messages: its number, and its title when it has one.
fn card_name(i: usize, v: &Value) -> String {
    match v["title"].as_str().filter(|t| !t.trim().is_empty()) {
        Some(t) => format!(
            "Card {} (“{}”)",
            i + 1,
            t.chars().take(40).collect::<String>()
        ),
        None => format!("Card {}", i + 1),
    }
}

// --- normalizing -----------------------------------------------------------------------------

/// Cards never reach past the widget's right and bottom edges.
fn fit_card(mut card: Card) -> Card {
    card.w = card.w.min(COLUMNS - card.x);
    card.h = card.h.min(ROWS - card.y);
    card
}

/// The first element of each id; a second one with the same id would take its place.
fn unique_elements(elements: Vec<Element>) -> Vec<Element> {
    let mut seen = HashSet::new();
    elements
        .into_iter()
        .filter(|e| seen.insert(e.id.clone()))
        .collect()
}

// --- validating and parsing ------------------------------------------------------------------

/// Check a layout as Homarr does when the widget's options are saved. The error names the
/// card, element or template and the field that is wrong. A valid layout comes back
/// normalized: unknown fields dropped, cards fitted into the grid, repeated element ids removed.
pub fn validate(v: &Value) -> Result<Layout, String> {
    let o = v
        .as_object()
        .ok_or("The layout must be a JSON object with version and cards.")?;
    if field(o, "version").and_then(Value::as_i64) != Some(VERSION) {
        return Err(format!("version must be {VERSION}."));
    }
    let cards = need(o, "cards")
        .map_err(|e| format!("{e}."))?
        .as_array()
        .ok_or("cards must be a list.")?;
    if cards.len() > MAX_CARDS {
        return Err(format!(
            "The layout has {} cards; the most is {MAX_CARDS}.",
            cards.len()
        ));
    }
    let mut out = Vec::with_capacity(cards.len());
    for (i, c) in cards.iter().enumerate() {
        let name = card_name(i, c);
        let co = object(c, &name)?;
        check_card_fields(co).map_err(|e| format!("{name}: {e}."))?;
        let raw = need(co, "elements")
            .map_err(|e| format!("{name}: {e}."))?
            .as_array()
            .ok_or_else(|| format!("{name}: elements must be a list."))?;
        if raw.len() > MAX_ELEMENTS {
            return Err(format!(
                "{name} has {} elements; the most is {MAX_ELEMENTS}.",
                raw.len()
            ));
        }
        let elements = raw
            .iter()
            .enumerate()
            .map(|(j, e)| {
                check_element(e).map_err(|err| format!("{name}, element {}: {err}.", j + 1))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let card = card_with(co, unique_elements(elements)).map_err(|e| format!("{name}: {e}."))?;
        out.push(fit_card(card));
    }
    let templates = match field(o, "templates") {
        None => None,
        Some(t) => {
            let t = t.as_array().ok_or("templates must be a list.")?;
            if t.len() > MAX_TEMPLATES {
                return Err(format!(
                    "The layout has {} templates; the most is {MAX_TEMPLATES}.",
                    t.len()
                ));
            }
            Some(
                t.iter()
                    .enumerate()
                    .map(|(i, v)| {
                        check_template(v).map_err(|e| format!("Template {}: {e}.", i + 1))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            )
        }
    };
    Ok(Layout {
        version: VERSION,
        cards: out,
        templates,
    })
}

/// Read a stored layout without ever failing (Homarr's parseSmartHomeLayout). A valid layout
/// is normalized as [`validate`] does; otherwise every valid card (with its valid elements)
/// and every valid template is kept and the rest dropped one by one, so a single bad entry
/// (from a newer version, say) never takes the whole layout with it.
pub fn parse(v: &Value) -> Layout {
    if let Ok(layout) = validate(v) {
        return layout;
    }
    let Some(o) = v.as_object().filter(|o| o.contains_key("cards")) else {
        return Layout::default();
    };
    let templates: Vec<Template> = o
        .get("templates")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| check_template(t).ok())
        .take(MAX_TEMPLATES)
        .collect();
    Layout {
        version: VERSION,
        cards: salvage_cards(&o["cards"]),
        templates: (!templates.is_empty()).then_some(templates),
    }
}

/// Every valid card of a stored list, each with its valid elements.
fn salvage_cards(v: &Value) -> Vec<Card> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let o = c.as_object()?;
            let valid: Vec<Element> = o
                .get("elements")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|e| check_element(e).ok())
                .collect();
            let mut elements = unique_elements(valid);
            elements.truncate(MAX_ELEMENTS);
            check_card_fields(o).ok()?;
            card_with(o, elements).ok().map(fit_card)
        })
        .take(MAX_CARDS)
        .collect()
}

/// Read an option value as stored or sent: a layout object, JSON text holding one, or nothing
/// (the empty layout). Text that isn't JSON is an error.
pub fn from_option(v: &Value) -> Result<Value, String> {
    match v {
        Value::Null => Ok(empty()),
        Value::String(s) if s.trim().is_empty() => Ok(empty()),
        Value::String(s) => serde_json::from_str(s).map_err(|e| format!("isn't valid JSON ({e})")),
        v => Ok(v.clone()),
    }
}

// --- what a layout needs from the integration -----------------------------------------------

impl Layout {
    /// Cards top to bottom, then left to right.
    fn in_reading_order(&self) -> Vec<&Card> {
        let mut cards: Vec<&Card> = self.cards.iter().collect();
        cards.sort_by_key(|c| (c.y, c.x));
        cards
    }

    /// Set the source of elements that name none to `source` (Hearth's shorthand for the
    /// widget's own integration).
    pub fn fill_sources(&mut self, source: &str) {
        for e in self.cards.iter_mut().flat_map(|c| c.elements.iter_mut()) {
            if e.source.is_empty() {
                e.source = source.to_string();
            }
        }
    }

    /// Every entity the cards show from `source`, once, in reading order, so the live
    /// selection asks for each a single time. Past the limit, the rest show as missing.
    pub fn entity_ids(&self, source: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        self.in_reading_order()
            .into_iter()
            .flat_map(|c| c.elements.iter())
            .filter(|e| e.source == source)
            .flat_map(Element::entity_ids)
            .filter(|id| seen.insert(id.clone()))
            .take(MAX_LIVE_ENTITIES)
            .collect()
    }

    /// Entities shown in graphs that use the shared 24-hour history.
    pub fn graph_entity_ids(&self, source: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        self.in_reading_order()
            .into_iter()
            .flat_map(|c| c.elements.iter())
            .filter(|e| e.source == source && e.options.view == "graph" && !e.has_own_history())
            .map(|e| e.entity_id.clone())
            .filter(|id| !id.is_empty() && seen.insert(id.clone()))
            .collect()
    }

    /// Graphs with their own history window or several lines.
    pub fn own_history_graphs(&self, source: &str) -> Vec<&Element> {
        self.in_reading_order()
            .into_iter()
            .flat_map(|c| c.elements.iter())
            .filter(|e| e.source == source && e.has_own_history() && !e.entity_id.is_empty())
            .collect()
    }
}

impl Element {
    /// Its own entity, the extra ones of a group or graph, and the one its condition reads.
    pub fn entity_ids(&self) -> Vec<String> {
        std::iter::once(self.entity_id.clone())
            .chain(self.options.entity_ids.iter().flatten().cloned())
            .chain(
                self.options
                    .condition
                    .iter()
                    .filter_map(|c| c.entity_id.clone()),
            )
            .filter(|id| !id.is_empty())
            .collect()
    }

    /// A graph with its own window or several lines loads its history itself.
    pub fn has_own_history(&self) -> bool {
        self.options.view == "graph"
            && (self.options.range.unwrap_or(DEFAULT_GRAPH_RANGE) != DEFAULT_GRAPH_RANGE
                || self
                    .options
                    .entity_ids
                    .as_ref()
                    .is_some_and(|ids| !ids.is_empty()))
    }

    /// The graph's lines: its own entity first, then the others, each once.
    pub fn graph_line_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        std::iter::once(self.entity_id.clone())
            .chain(self.options.entity_ids.iter().flatten().cloned())
            .filter(|id| !id.is_empty() && seen.insert(id.clone()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A layout shaped like the ones Homarr's editor saves (a plug card from its presets, a
    /// climate card and a heading), plus a template.
    fn sample() -> Value {
        json!({
            "version": 1,
            "cards": [
                {
                    "id": "c1", "x": 0, "y": 0, "w": 6, "h": 4, "title": "Plug", "colors": "accent", "accent": "teal",
                    "elements": [
                        { "id": "e1", "source": "ha1", "entityId": "switch.plug", "view": "tile", "x": 0, "y": 0, "w": 6, "h": 2 },
                        { "id": "e2", "source": "ha1", "entityId": "sensor.plug_power", "view": "value",
                          "rules": [{ "op": "gt", "value": "1000", "color": "red" }, { "op": "gt", "value": "0", "color": "#22c55e" }],
                          "decimals": 1, "unit": "kW", "factor": 0.001, "x": 0, "y": 2, "w": 3, "h": 1 },
                        { "id": "e3", "source": "ha1", "entityId": "sensor.plug_power", "view": "graph", "range": 6, "showMinMax": true, "scaleMin": 0 }
                    ]
                },
                {
                    "id": "c2", "x": 6, "y": 0, "w": 6, "h": 6, "colors": "state", "readOnly": true,
                    "elements": [
                        { "id": "h1", "source": "", "entityId": "", "view": "heading", "label": "Climate", "icon": "air-conditioning", "align": "center" },
                        { "id": "g1", "source": "ha1", "entityId": "sensor.t1", "view": "group", "aggregate": "avg", "entityIds": ["sensor.t2", "sensor.t3"] },
                        { "id": "s1", "source": "ha1", "entityId": "fan.x", "view": "slider", "accent": "neutral",
                          "condition": { "op": "eq", "value": "on", "entityId": "switch.power", "collapse": true } },
                        { "id": "gr", "source": "ha1", "entityId": "sensor.t1", "view": "graph" }
                    ]
                }
            ],
            "templates": [
                { "id": "t1", "name": "Plug", "w": 4, "h": 3,
                  "elements": [{ "view": "tile", "match": { "domain": "switch", "name": "Plug" }, "binding": "e0" }] }
            ]
        })
    }

    #[test]
    fn valid_layouts_pass_and_round_trip() {
        let layout = validate(&sample()).unwrap();
        assert_eq!(layout.cards.len(), 2);
        assert_eq!(layout.cards[0].elements.len(), 3);
        assert_eq!(layout.templates.as_ref().unwrap().len(), 1);
        let stored = serde_json::to_value(&layout).unwrap();
        assert_eq!(stored["cards"][0]["elements"][1]["factor"], json!(0.001));
        assert_eq!(
            stored["templates"][0]["elements"][0]["match"]["domain"],
            json!("switch")
        );
        // Unset options stay unset.
        assert!(stored["cards"][0]["elements"][0].get("label").is_none());
        assert_eq!(validate(&stored).unwrap(), layout);
    }

    #[test]
    fn unknown_fields_are_dropped_and_cards_fitted() {
        let mut v = sample();
        v["future"] = json!(true);
        v["cards"][0]["x"] = json!(10);
        v["cards"][0]["elements"][0]["sparkle"] = json!("yes");
        // A repeated element id: the first one stays.
        v["cards"][0]["elements"][2]["id"] = json!("e1");
        let layout = validate(&v).unwrap();
        assert_eq!(layout.cards[0].w, 2);
        assert_eq!(layout.cards[0].elements.len(), 2);
        let stored = serde_json::to_value(&layout).unwrap();
        assert!(stored.get("future").is_none());
        assert!(stored["cards"][0]["elements"][0].get("sparkle").is_none());
    }

    #[test]
    fn errors_say_where() {
        let mut v = sample();
        v["cards"][1]["elements"][2]["view"] = json!("slidr");
        let e = validate(&v).unwrap_err();
        assert!(
            e.starts_with("Card 2, element 3: view must be one of: control"),
            "{e}"
        );

        let mut v = sample();
        v["cards"][0]["elements"][1]["rules"][1]["color"] = json!("#12345");
        let e = validate(&v).unwrap_err();
        assert!(
            e.starts_with("Card 1 (“Plug”), element 2: rules[2].color must be"),
            "{e}"
        );

        let mut v = sample();
        v["cards"][0]["w"] = json!(13);
        assert_eq!(
            validate(&v).unwrap_err(),
            "Card 1 (“Plug”): w must be a whole number from 1 to 12."
        );

        let mut v = sample();
        v["cards"][0]["elements"][2]["range"] = json!(12);
        assert!(
            validate(&v)
                .unwrap_err()
                .contains("range must be 1, 6, 24 or 168")
        );

        let mut v = sample();
        v["cards"][0]["elements"][1]["factor"] = json!(0);
        assert!(
            validate(&v)
                .unwrap_err()
                .contains("factor must be more than 0")
        );

        let mut v = sample();
        v["cards"][1]["elements"][0]["icon"] = json!("Air_Con");
        assert!(
            validate(&v)
                .unwrap_err()
                .contains("icon must be an icon name")
        );

        let mut v = sample();
        v["templates"][0]["name"] = json!("");
        assert_eq!(
            validate(&v).unwrap_err(),
            "Template 1: name can't be empty."
        );

        assert_eq!(
            validate(&json!({ "version": 2, "cards": [] })).unwrap_err(),
            "version must be 1."
        );
        assert!(validate(&json!([])).is_err());
        assert!(
            validate(&json!({ "version": 1 }))
                .unwrap_err()
                .contains("cards is missing")
        );
    }

    #[test]
    fn limits_are_enforced() {
        let card = |i: usize| json!({ "id": format!("c{i}"), "x": 0, "y": 0, "w": 2, "h": 2, "elements": [] });
        let many: Vec<Value> = (0..41).map(card).collect();
        let e = validate(&json!({ "version": 1, "cards": many })).unwrap_err();
        assert_eq!(e, "The layout has 41 cards; the most is 40.");

        let element = |i: usize| json!({ "id": format!("e{i}"), "source": "", "entityId": "", "view": "spacer" });
        let mut c = card(0);
        c["elements"] = Value::Array((0..41).map(element).collect());
        let e = validate(&json!({ "version": 1, "cards": [c] })).unwrap_err();
        assert_eq!(e, "Card 1 has 41 elements; the most is 40.");

        let mut v = sample();
        let rule = json!({ "op": "eq", "value": "on", "color": "red" });
        v["cards"][0]["elements"][1]["rules"] = Value::Array(vec![rule; 7]);
        assert!(
            validate(&v)
                .unwrap_err()
                .contains("rules has 7 entries; the most is 6")
        );

        let mut v = sample();
        v["cards"][0]["title"] = json!("x".repeat(81));
        assert!(
            validate(&v)
                .unwrap_err()
                .contains("title is longer than 80 characters")
        );

        let mut v = sample();
        let t = v["templates"][0].clone();
        v["templates"] = Value::Array(vec![t; 21]);
        assert!(
            validate(&v)
                .unwrap_err()
                .contains("21 templates; the most is 20")
        );
    }

    #[test]
    fn parse_salvages_one_by_one() {
        let mut v = sample();
        // A broken element, a broken card and a broken template among good ones.
        v["cards"][0]["elements"][1]["view"] = json!("hologram");
        v["cards"][1]["x"] = json!(-1);
        v["cards"].as_array_mut().unwrap().push(json!("not a card"));
        v["templates"]
            .as_array_mut()
            .unwrap()
            .push(json!({ "id": "t2", "name": "" }));
        assert!(validate(&v).is_err());
        let layout = parse(&v);
        assert_eq!(layout.version, 1);
        assert_eq!(layout.cards.len(), 1);
        let ids: Vec<&str> = layout.cards[0]
            .elements
            .iter()
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(ids, ["e1", "e3"]);
        assert_eq!(layout.templates.as_ref().unwrap().len(), 1);
    }

    #[test]
    fn parse_salvage_keeps_limits_and_ignores_version() {
        let element = |i: usize| json!({ "id": format!("e{}", i % 45), "source": "", "entityId": "", "view": "divider" });
        let card = |i: usize| {
            json!({ "id": format!("c{i}"), "x": 11, "y": 11, "w": 12, "h": 12,
                    "elements": (0..50).map(element).collect::<Vec<_>>() })
        };
        let v = json!({ "version": 7, "cards": (0..45).map(card).collect::<Vec<_>>(), "templates": "nope" });
        let layout = parse(&v);
        assert_eq!(layout.cards.len(), MAX_CARDS);
        // 45 unique ids, then cut to 40.
        assert_eq!(layout.cards[0].elements.len(), MAX_ELEMENTS);
        assert_eq!((layout.cards[0].w, layout.cards[0].h), (1, 1));
        assert!(layout.templates.is_none());
    }

    #[test]
    fn parse_never_fails() {
        for v in [
            json!(null),
            json!("text"),
            json!(3),
            json!({ "version": 1 }),
            json!({ "cards": "x" }),
        ] {
            assert_eq!(parse(&v), Layout::default());
        }
    }

    #[test]
    fn option_values_accept_text_or_objects() {
        assert_eq!(from_option(&json!("")).unwrap(), empty());
        assert_eq!(from_option(&Value::Null).unwrap(), empty());
        assert_eq!(
            from_option(&json!("{\"version\":1,\"cards\":[]}")).unwrap(),
            empty()
        );
        assert!(
            from_option(&json!("{oops"))
                .unwrap_err()
                .starts_with("isn't valid JSON")
        );
        assert_eq!(from_option(&sample()).unwrap(), sample());
    }

    #[test]
    fn layout_entities_in_reading_order() {
        let mut layout = validate(&sample()).unwrap();
        layout.fill_sources("ha1");
        assert_eq!(
            layout.entity_ids("ha1"),
            [
                "switch.plug",
                "sensor.plug_power",
                "sensor.t1",
                "sensor.t2",
                "sensor.t3",
                "fan.x",
                "switch.power"
            ]
        );
        assert!(layout.entity_ids("other").is_empty());
        // The 6-hour graph has its own history; the default one shares the day.
        assert_eq!(layout.graph_entity_ids("ha1"), ["sensor.t1"]);
        let own = layout.own_history_graphs("ha1");
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].id, "e3");
        assert_eq!(own[0].graph_line_ids(), ["sensor.plug_power"]);
        // The heading had no source and now names the widget's integration.
        assert_eq!(layout.cards[1].elements[0].source, "ha1");
    }
}
