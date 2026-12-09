//! Boards: appearance, sections and the grid of items on each.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{AssertSqlSafe, FromRow, SqlitePool};

use crate::db::{self, DbResult, clip, is_safe_url};
use crate::{fonts, scenes, widgets};

/// How a board looks. Stored as JSON so new settings need no migration.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Appearance {
    /// Shown in the header; the board name when empty.
    pub page_title: String,
    /// The browser tab title; the page title when empty.
    pub meta_title: String,
    pub logo_image_url: String,
    pub favicon_image_url: String,
    /// One of `scenes::SCENES`, "custom" for `background_image_url`, or "random".
    pub scene: String,
    pub background_image_url: String,
    /// With a random scene: the section to pick from (empty for all of them)…
    pub shuffle_group: String,
    /// …and how often it changes, in minutes (one of `scenes::SHUFFLE_MINUTES`; 0 is every visit).
    pub shuffle_minutes: u32,
    /// Frost in px (0–40), glass tint and background dim in percent. Each is the scene's own
    /// (`scenes::Glass`) when unset.
    pub blur: Option<i32>,
    pub glass: Option<i32>,
    pub dim: Option<i32>,
    /// Overrides the scene's accent colour (a CSS colour), when set.
    pub accent: String,
    /// Grid columns on wide screens.
    pub column_count: u32,
    /// Corner radius of items: "xs", "sm", "md", "lg", "xl".
    pub item_radius: String,
    /// The display font (`fonts::FONTS`): the board title, the clock, headings and big figures.
    pub font: String,
    pub custom_css: String,
    /// Hide the up/down lights on app items.
    pub disable_status: bool,
    /// The header's board title: "full", "compact" or "hidden".
    pub header_title: String,
    /// The header's search: "bar", "icon" or "hidden" (F, ⌘K and / still open it).
    pub header_search: String,
    /// Where the title sits: "left" or "center".
    pub header_align: String,
    /// How tall the header is: "normal", or "slim" (smaller controls, less space around it).
    pub header_size: String,
    /// Weather in the header: "off", "now" (current conditions) or "forecast" (and the days ahead).
    pub header_weather: String,
    /// The header weather's place and units, as weather widget options: location,
    /// isFormatFahrenheit, forecastDayCount, showCurrentWindSpeed, useImperialSpeed,
    /// animateIcons, dateFormat (the widget's patterns, or "ddd" for the short weekday, the
    /// header's default).
    pub header_weather_options: Value,
    /// Which side of the header the weather sits on: "right" (by the buttons) or "left".
    pub header_weather_side: String,
}

/// The choices for each header setting; the first is the default.
pub const HEADER_TITLE: &[&str] = &["full", "compact", "hidden"];
pub const HEADER_SEARCH: &[&str] = &["bar", "icon", "hidden"];
pub const HEADER_ALIGN: &[&str] = &["left", "center"];
pub const HEADER_SIZE: &[&str] = &["normal", "slim"];
pub const HEADER_WEATHER: &[&str] = &["off", "now", "forecast"];
pub const HEADER_WEATHER_SIDE: &[&str] = &["right", "left"];

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            page_title: String::new(),
            meta_title: String::new(),
            logo_image_url: String::new(),
            favicon_image_url: String::new(),
            scene: scenes::DEFAULT.into(),
            background_image_url: String::new(),
            shuffle_group: String::new(),
            shuffle_minutes: 60,
            blur: None,
            glass: None,
            dim: None,
            accent: String::new(),
            column_count: 10,
            item_radius: "md".into(),
            font: fonts::DEFAULT.into(),
            custom_css: String::new(),
            disable_status: false,
            header_title: HEADER_TITLE[0].into(),
            header_search: HEADER_SEARCH[0].into(),
            header_align: HEADER_ALIGN[0].into(),
            header_size: HEADER_SIZE[0].into(),
            header_weather: HEADER_WEATHER[0].into(),
            header_weather_options: Value::Object(Default::default()),
            header_weather_side: HEADER_WEATHER_SIDE[0].into(),
        }
    }
}

impl Appearance {
    pub fn normalized(mut self) -> Self {
        self.page_title = clip(&self.page_title, 80);
        self.meta_title = clip(&self.meta_title, 80);
        for u in [
            &mut self.logo_image_url,
            &mut self.favicon_image_url,
            &mut self.background_image_url,
        ] {
            *u = u.trim().to_string();
            if !u.is_empty() && !is_safe_url(u) {
                u.clear();
            }
        }
        if !scenes::is_group(&self.shuffle_group) {
            self.shuffle_group.clear();
        }
        if !scenes::SHUFFLE_MINUTES.contains(&self.shuffle_minutes) {
            self.shuffle_minutes = 60;
        }
        if self.scene != "custom"
            && self.scene != scenes::RANDOM
            && scenes::get(&self.scene).is_none()
        {
            self.scene = scenes::DEFAULT.into();
        }
        if self.scene == "custom" && self.background_image_url.is_empty() {
            self.scene = scenes::DEFAULT.into();
        }
        // Boards saved before scenes had their own glass all stored these three; nobody chose them,
        // so they follow the scene now.
        if (self.blur, self.glass, self.dim) == (Some(18), Some(22), Some(10)) {
            (self.blur, self.glass, self.dim) = (None, None, None);
        }
        self.blur = self.blur.map(|v| v.clamp(0, 40));
        self.glass = self.glass.map(|v| v.clamp(0, 90));
        self.dim = self.dim.map(|v| v.clamp(0, 90));
        self.accent = self.accent.trim().to_string();
        let colour_ok = self.accent.len() <= 32
            && self
                .accent
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || " #(),.%".contains(c));
        if !colour_ok {
            self.accent.clear();
        }
        self.column_count = self.column_count.clamp(1, 24);
        if fonts::get(&self.font).is_none() {
            self.font = fonts::DEFAULT.into();
        }
        if !["xs", "sm", "md", "lg", "xl"].contains(&self.item_radius.as_str()) {
            self.item_radius = "md".into();
        }
        for (v, choices) in [
            (&mut self.header_title, HEADER_TITLE),
            (&mut self.header_search, HEADER_SEARCH),
            (&mut self.header_align, HEADER_ALIGN),
            (&mut self.header_size, HEADER_SIZE),
            (&mut self.header_weather, HEADER_WEATHER),
            (&mut self.header_weather_side, HEADER_WEATHER_SIDE),
        ] {
            if !choices.contains(&v.as_str()) {
                *v = choices[0].into();
            }
        }
        if !self.header_weather_options.is_object() {
            self.header_weather_options = Value::Object(Default::default());
        }
        self.custom_css = self
            .custom_css
            .chars()
            .take(20_000)
            .collect::<String>()
            .replace("</", "<\\/");
        self
    }

    pub fn radius_px(&self) -> u32 {
        match self.item_radius.as_str() {
            "xs" => 4,
            "sm" => 9,
            "lg" => 20,
            "xl" => 28,
            _ => 15,
        }
    }
}

#[derive(Clone, Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct BoardRow {
    pub id: String,
    pub name: String,
    pub is_public: bool,
    pub creator_id: Option<String>,
    #[serde(skip)]
    pub appearance: String,
}

impl BoardRow {
    pub fn appearance(&self) -> Appearance {
        serde_json::from_str::<Appearance>(&self.appearance)
            .unwrap_or_default()
            .normalized()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub id: String,
    /// "empty" or "category"
    pub kind: String,
    pub name: String,
    pub position: i64,
    pub collapsed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub section_id: String,
    pub kind: String,
    pub options: Value,
    /// `title`, `customCssClasses`, `borderColor` (as in Homarr).
    pub advanced_options: Value,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub integration_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Content {
    pub sections: Vec<Section>,
    pub items: Vec<Item>,
}

// --- reads ---------------------------------------------------------------------------------

const BOARD_COLUMNS: &str = "id, name, is_public, creator_id, appearance";

pub async fn list(pool: &SqlitePool) -> DbResult<Vec<BoardRow>> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {BOARD_COLUMNS} FROM boards ORDER BY name COLLATE NOCASE"
    )))
    .fetch_all(pool)
    .await
}

pub async fn by_name(pool: &SqlitePool, name: &str) -> DbResult<Option<BoardRow>> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {BOARD_COLUMNS} FROM boards WHERE name = ?"
    )))
    .bind(name)
    .fetch_optional(pool)
    .await
}

pub async fn by_id(pool: &SqlitePool, id: &str) -> DbResult<Option<BoardRow>> {
    sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {BOARD_COLUMNS} FROM boards WHERE id = ?"
    )))
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn content(pool: &SqlitePool, board_id: &str) -> DbResult<Content> {
    let sections: Vec<Section> = sqlx::query_as(
        "SELECT id, kind, name, position, collapsed FROM board_sections WHERE board_id = ? ORDER BY position",
    )
    .bind(board_id)
    .fetch_all(pool)
    .await?;
    let rows: Vec<(String, String, String, String, String, u32, u32, u32, u32)> = sqlx::query_as(
        "SELECT id, section_id, kind, options, advanced_options, x, y, w, h FROM items WHERE board_id = ? ORDER BY y, x",
    )
    .bind(board_id)
    .fetch_all(pool)
    .await?;
    let links: Vec<(String, String)> = sqlx::query_as(
        "SELECT ii.item_id, ii.integration_id FROM item_integrations ii JOIN items i ON i.id = ii.item_id WHERE i.board_id = ?",
    )
    .bind(board_id)
    .fetch_all(pool)
    .await?;
    let mut by_item: HashMap<String, Vec<String>> = HashMap::new();
    for (item, integ) in links {
        by_item.entry(item).or_default().push(integ);
    }
    let items = rows
        .into_iter()
        .map(|(id, section_id, kind, options, adv, x, y, w, h)| Item {
            integration_ids: by_item.remove(&id).unwrap_or_default(),
            id,
            section_id,
            kind,
            options: serde_json::from_str(&options).unwrap_or(Value::Object(Default::default())),
            advanced_options: serde_json::from_str(&adv)
                .unwrap_or(Value::Object(Default::default())),
            x,
            y,
            w,
            h,
        })
        .collect();
    Ok(Content { sections, items })
}

pub async fn item(pool: &SqlitePool, item_id: &str) -> DbResult<Option<(String, Item)>> {
    let row: Option<(String, String, String, String, String, u32, u32, u32, u32)> = sqlx::query_as(
        "SELECT board_id, section_id, kind, options, advanced_options, x, y, w, h FROM items WHERE id = ?",
    )
    .bind(item_id)
    .fetch_optional(pool)
    .await?;
    let Some((board_id, section_id, kind, options, adv, x, y, w, h)) = row else {
        return Ok(None);
    };
    let integration_ids =
        sqlx::query_scalar("SELECT integration_id FROM item_integrations WHERE item_id = ?")
            .bind(item_id)
            .fetch_all(pool)
            .await?;
    Ok(Some((
        board_id,
        Item {
            id: item_id.to_string(),
            section_id,
            kind,
            options: serde_json::from_str(&options).unwrap_or_default(),
            advanced_options: serde_json::from_str(&adv).unwrap_or_default(),
            x,
            y,
            w,
            h,
            integration_ids,
        },
    )))
}

// --- writes --------------------------------------------------------------------------------

pub fn valid_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.len() > 64 {
        return Err("Board names are 1 to 64 characters.".into());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(
            "Use only letters, numbers, - and _ in board names (they become the address).".into(),
        );
    }
    Ok(name.to_string())
}

pub async fn create(
    pool: &SqlitePool,
    name: &str,
    is_public: bool,
    creator: Option<&str>,
) -> DbResult<String> {
    let id = db::new_id();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO boards (id, name, is_public, creator_id, appearance) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(name)
    .bind(is_public)
    .bind(creator)
    .bind(serde_json::to_string(&Appearance::default()).unwrap())
    .execute(&mut *tx)
    .await?;
    // Every board starts with one untitled section to drop items into.
    sqlx::query("INSERT INTO board_sections (id, board_id, kind, name, position) VALUES (?, ?, 'empty', '', 0)")
        .bind(db::new_id())
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn rename(pool: &SqlitePool, id: &str, name: &str) -> DbResult<()> {
    sqlx::query("UPDATE boards SET name = ? WHERE id = ?")
        .bind(name)
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn set_public(pool: &SqlitePool, id: &str, public: bool) -> DbResult<()> {
    sqlx::query("UPDATE boards SET is_public = ? WHERE id = ?")
        .bind(public)
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn save_appearance(pool: &SqlitePool, id: &str, a: &Appearance) -> DbResult<()> {
    sqlx::query("UPDATE boards SET appearance = ? WHERE id = ?")
        .bind(serde_json::to_string(a).unwrap())
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

pub async fn delete(pool: &SqlitePool, id: &str) -> DbResult<()> {
    sqlx::query("DELETE FROM boards WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await
        .map(|_| ())
}

/// Copy a board, its sections and items, under a new name.
pub async fn duplicate(
    pool: &SqlitePool,
    id: &str,
    name: &str,
    creator: Option<&str>,
) -> DbResult<Option<String>> {
    let Some(b) = by_id(pool, id).await? else {
        return Ok(None);
    };
    let c = content(pool, id).await?;
    let new_id = db::new_id();
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO boards (id, name, is_public, creator_id, appearance) VALUES (?, ?, 0, ?, ?)",
    )
    .bind(&new_id)
    .bind(name)
    .bind(creator)
    .bind(&b.appearance)
    .execute(&mut *tx)
    .await?;
    let mut section_ids = HashMap::new();
    for s in &c.sections {
        let sid = db::new_id();
        section_ids.insert(s.id.clone(), sid.clone());
        sqlx::query("INSERT INTO board_sections (id, board_id, kind, name, position, collapsed) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(&sid)
            .bind(&new_id)
            .bind(&s.kind)
            .bind(&s.name)
            .bind(s.position)
            .bind(s.collapsed)
            .execute(&mut *tx)
            .await?;
    }
    for i in &c.items {
        let iid = db::new_id();
        sqlx::query(
            "INSERT INTO items (id, board_id, section_id, kind, options, advanced_options, x, y, w, h)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&iid)
        .bind(&new_id)
        .bind(&section_ids[&i.section_id])
        .bind(&i.kind)
        .bind(i.options.to_string())
        .bind(i.advanced_options.to_string())
        .bind(i.x)
        .bind(i.y)
        .bind(i.w)
        .bind(i.h)
        .execute(&mut *tx)
        .await?;
        for integ in &i.integration_ids {
            sqlx::query("INSERT INTO item_integrations (item_id, integration_id) VALUES (?, ?)")
                .bind(&iid)
                .bind(integ)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(Some(new_id))
}

/// Check a board's content as sent by the editor. `may_use` says whether the editor may
/// attach an integration they didn't already have on that item.
pub fn validate_content(
    mut c: Content,
    columns: u32,
    previous: &Content,
    may_use: &HashSet<String>,
) -> Result<Content, String> {
    if c.sections.is_empty() {
        return Err("A board needs at least one section.".into());
    }
    if c.sections.len() > 200 || c.items.len() > 2000 {
        return Err("That's more sections or items than a board can hold.".into());
    }
    let mut seen = HashSet::new();
    for (i, s) in c.sections.iter_mut().enumerate() {
        if !seen.insert(s.id.clone()) || s.id.is_empty() || s.id.len() > 40 {
            return Err("Two sections share an id.".into());
        }
        if s.kind != "category" {
            s.kind = "empty".into();
            s.name.clear();
        }
        s.name = clip(&s.name, 80);
        s.position = i as i64;
    }
    let old_links: HashMap<&str, &Vec<String>> = previous
        .items
        .iter()
        .map(|i| (i.id.as_str(), &i.integration_ids))
        .collect();
    let mut item_ids = HashSet::new();
    for item in &mut c.items {
        if !item_ids.insert(item.id.clone()) || item.id.is_empty() || item.id.len() > 40 {
            return Err("Two items share an id.".into());
        }
        if !seen.contains(&item.section_id) {
            return Err("An item is in a section that doesn't exist.".into());
        }
        clean_item(item, columns)?;
        let before = old_links.get(item.id.as_str());
        for id in &item.integration_ids {
            let had = before.is_some_and(|b| b.contains(id));
            if !had && !may_use.contains(id) {
                return Err("You can't use one of the chosen integrations.".into());
            }
        }
    }
    Ok(c)
}

/// Fit an item to the grid and its widget: size and position in range, options with defaults
/// filled in, advanced options cleaned. Returns the widget's definition.
pub fn clean_item(item: &mut Item, columns: u32) -> Result<&'static widgets::WidgetDef, String> {
    let def = widgets::REGISTRY
        .def(&item.kind)
        .ok_or_else(|| format!("Unknown widget “{}”.", item.kind))?;
    item.w = item.w.clamp(1, columns);
    // At least one square cell tall.
    item.h = item
        .h
        .clamp(widgets::ROWS_PER_CELL, 40 * widgets::ROWS_PER_CELL);
    item.x = item.x.min(columns - item.w);
    item.y = item.y.min(20_000);
    item.options = def.resolve_options(&item.options);
    if let Some(clean) = widgets::REGISTRY.clean.get(def.kind) {
        clean(&mut item.options)?;
    }
    let adv = &item.advanced_options;
    item.advanced_options = serde_json::json!({
        "title": clip(adv["title"].as_str().unwrap_or(""), 80),
        "customCssClasses": adv["customCssClasses"].as_array().cloned().unwrap_or_default()
            .into_iter().filter_map(|v| v.as_str().map(|s| clip(s, 40)))
            .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .collect::<Vec<_>>(),
        "borderColor": clip(adv["borderColor"].as_str().unwrap_or(""), 32),
    });
    item.integration_ids.dedup();
    if let Some(max) = def.max_integrations {
        item.integration_ids.truncate(max);
    }
    Ok(def)
}

/// The first spot, top to bottom then left to right, where a `w`×`h` item fits among a
/// section's items. `skip` leaves out an item being moved.
pub fn free_spot(
    items: &[Item],
    section_id: &str,
    w: u32,
    h: u32,
    columns: u32,
    skip: Option<&str>,
) -> (u32, u32) {
    let taken: Vec<&Item> = items
        .iter()
        .filter(|i| i.section_id == section_id && Some(i.id.as_str()) != skip)
        .collect();
    let w = w.clamp(1, columns.max(1));
    let overlaps = |x: u32, y: u32| {
        taken
            .iter()
            .any(|t| x < t.x + t.w && t.x < x + w && y < t.y + t.h && t.y < y + h)
    };
    let bottom = taken.iter().map(|t| t.y + t.h).max().unwrap_or(0);
    for y in 0..=bottom {
        for x in 0..=(columns.saturating_sub(w)) {
            if !overlaps(x, y) {
                return (x, y);
            }
        }
    }
    (0, bottom)
}

/// Whether any section or item id in `c` already belongs to a different board (so an
/// editor can't reach into a board they can't change by reusing its ids).
pub async fn uses_foreign_ids(pool: &SqlitePool, board_id: &str, c: &Content) -> DbResult<bool> {
    for s in &c.sections {
        let owner: Option<String> =
            sqlx::query_scalar("SELECT board_id FROM board_sections WHERE id = ?")
                .bind(&s.id)
                .fetch_optional(pool)
                .await?;
        if owner.is_some_and(|o| o != board_id) {
            return Ok(true);
        }
    }
    for i in &c.items {
        let owner: Option<String> = sqlx::query_scalar("SELECT board_id FROM items WHERE id = ?")
            .bind(&i.id)
            .fetch_optional(pool)
            .await?;
        if owner.is_some_and(|o| o != board_id) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Replace a board's sections and items with validated content.
pub async fn save_content(pool: &SqlitePool, board_id: &str, c: &Content) -> DbResult<()> {
    let mut tx = pool.begin().await?;
    // Remove what's gone; upsert the rest.
    let keep_sections: Vec<&str> = c.sections.iter().map(|s| s.id.as_str()).collect();
    let keep_items: Vec<&str> = c.items.iter().map(|i| i.id.as_str()).collect();
    let existing_items: Vec<String> = sqlx::query_scalar("SELECT id FROM items WHERE board_id = ?")
        .bind(board_id)
        .fetch_all(&mut *tx)
        .await?;
    for id in existing_items
        .iter()
        .filter(|id| !keep_items.contains(&id.as_str()))
    {
        sqlx::query("DELETE FROM items WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    let existing_sections: Vec<String> =
        sqlx::query_scalar("SELECT id FROM board_sections WHERE board_id = ?")
            .bind(board_id)
            .fetch_all(&mut *tx)
            .await?;
    for s in &c.sections {
        sqlx::query(
            "INSERT INTO board_sections (id, board_id, kind, name, position, collapsed) VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (id) DO UPDATE SET kind = excluded.kind, name = excluded.name,
                position = excluded.position, collapsed = excluded.collapsed
             WHERE board_sections.board_id = excluded.board_id",
        )
        .bind(&s.id)
        .bind(board_id)
        .bind(&s.kind)
        .bind(&s.name)
        .bind(s.position)
        .bind(s.collapsed)
        .execute(&mut *tx)
        .await?;
    }
    for i in &c.items {
        write_item(&mut tx, board_id, i).await?;
    }
    for id in existing_sections
        .iter()
        .filter(|id| !keep_sections.contains(&id.as_str()))
    {
        sqlx::query("DELETE FROM board_sections WHERE id = ? AND board_id = ?")
            .bind(id)
            .bind(board_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// Insert or update one item and its integrations. Never touches another board's item.
async fn write_item(tx: &mut sqlx::SqliteConnection, board_id: &str, i: &Item) -> DbResult<()> {
    sqlx::query(
        "INSERT INTO items (id, board_id, section_id, kind, options, advanced_options, x, y, w, h)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (id) DO UPDATE SET section_id = excluded.section_id, kind = excluded.kind,
            options = excluded.options, advanced_options = excluded.advanced_options,
            x = excluded.x, y = excluded.y, w = excluded.w, h = excluded.h
         WHERE items.board_id = excluded.board_id",
    )
    .bind(&i.id)
    .bind(board_id)
    .bind(&i.section_id)
    .bind(&i.kind)
    .bind(i.options.to_string())
    .bind(i.advanced_options.to_string())
    .bind(i.x)
    .bind(i.y)
    .bind(i.w)
    .bind(i.h)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM item_integrations WHERE item_id = ? AND item_id IN (SELECT id FROM items WHERE board_id = ?)")
        .bind(&i.id)
        .bind(board_id)
        .execute(&mut *tx)
        .await?;
    for integ in &i.integration_ids {
        sqlx::query(
            "INSERT OR IGNORE INTO item_integrations (item_id, integration_id)
             SELECT ?, id FROM integrations WHERE id = ? AND EXISTS (SELECT 1 FROM items WHERE id = ? AND board_id = ?)",
        )
        .bind(&i.id)
        .bind(integ)
        .bind(&i.id)
        .bind(board_id)
        .execute(&mut *tx)
        .await?;
    }
    Ok(())
}

/// Save one item (new or changed), leaving the rest of the board alone.
pub async fn save_item(pool: &SqlitePool, board_id: &str, item: &Item) -> DbResult<()> {
    let mut tx = pool.begin().await?;
    write_item(&mut tx, board_id, item).await?;
    tx.commit().await
}

pub async fn delete_item(pool: &SqlitePool, board_id: &str, item_id: &str) -> DbResult<bool> {
    let r = sqlx::query("DELETE FROM items WHERE id = ? AND board_id = ?")
        .bind(item_id)
        .bind(board_id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// Add a named category at the bottom of a board.
pub async fn add_section(pool: &SqlitePool, board_id: &str, name: &str) -> DbResult<Section> {
    let position: i64 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM board_sections WHERE board_id = ?",
    )
    .bind(board_id)
    .fetch_one(pool)
    .await?;
    let s = Section {
        id: db::new_id(),
        kind: "category".into(),
        name: clip(name, 80),
        position,
        collapsed: false,
    };
    sqlx::query("INSERT INTO board_sections (id, board_id, kind, name, position, collapsed) VALUES (?, ?, 'category', ?, ?, 0)")
        .bind(&s.id)
        .bind(board_id)
        .bind(&s.name)
        .bind(s.position)
        .execute(pool)
        .await?;
    Ok(s)
}

pub async fn update_section(pool: &SqlitePool, board_id: &str, s: &Section) -> DbResult<()> {
    sqlx::query("UPDATE board_sections SET name = ?, collapsed = ? WHERE id = ? AND board_id = ?")
        .bind(&s.name)
        .bind(s.collapsed)
        .bind(&s.id)
        .bind(board_id)
        .execute(pool)
        .await
        .map(|_| ())
}

/// Remove a section. Its items move into `move_to`, `below` rows down, or are deleted with it.
pub async fn remove_section(
    pool: &SqlitePool,
    board_id: &str,
    id: &str,
    move_to: Option<(&str, u32)>,
) -> DbResult<u64> {
    let mut tx = pool.begin().await?;
    let moved = match move_to {
        Some((to, below)) => sqlx::query(
            "UPDATE items SET section_id = ?, y = y + ? WHERE section_id = ? AND board_id = ?",
        )
        .bind(to)
        .bind(below)
        .bind(id)
        .bind(board_id)
        .execute(&mut *tx)
        .await?
        .rows_affected(),
        None => 0,
    };
    sqlx::query("DELETE FROM board_sections WHERE id = ? AND board_id = ?")
        .bind(id)
        .bind(board_id)
        .execute(&mut *tx)
        .await?;
    // Close the gap in positions.
    let ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM board_sections WHERE board_id = ? ORDER BY position")
            .bind(board_id)
            .fetch_all(&mut *tx)
            .await?;
    for (n, sid) in ids.iter().enumerate() {
        sqlx::query("UPDATE board_sections SET position = ? WHERE id = ?")
            .bind(n as i64)
            .bind(sid)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(moved)
}

/// Update just one item's options (e.g. a notebook saving its text in view mode).
pub async fn set_item_options(pool: &SqlitePool, item_id: &str, options: &Value) -> DbResult<()> {
    sqlx::query("UPDATE items SET options = ? WHERE id = ?")
        .bind(options.to_string())
        .bind(item_id)
        .execute(pool)
        .await
        .map(|_| ())
}

// --- permissions ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Grant {
    pub user_id: Option<String>,
    pub group_id: Option<String>,
    pub permission: String,
}

/// `table` and `column` are `'static` so only names written in the code can reach the SQL.
pub async fn grants(
    pool: &SqlitePool,
    table: &'static str,
    column: &'static str,
    id: &str,
) -> DbResult<Vec<Grant>> {
    let rows: Vec<(Option<String>, Option<String>, String)> = sqlx::query_as(AssertSqlSafe(
        format!("SELECT user_id, group_id, permission FROM {table} WHERE {column} = ?"),
    ))
    .bind(id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(user_id, group_id, permission)| Grant {
            user_id,
            group_id,
            permission,
        })
        .collect())
}

pub async fn set_grants(
    pool: &SqlitePool,
    table: &'static str,
    column: &'static str,
    id: &str,
    grants: &[Grant],
) -> DbResult<()> {
    let mut tx = pool.begin().await?;
    sqlx::query(AssertSqlSafe(format!(
        "DELETE FROM {table} WHERE {column} = ?"
    )))
    .bind(id)
    .execute(&mut *tx)
    .await?;
    for g in grants {
        sqlx::query(AssertSqlSafe(format!("INSERT OR IGNORE INTO {table} ({column}, user_id, group_id, permission) VALUES (?, ?, ?, ?)")))
            .bind(id)
            .bind(&g.user_id)
            .bind(&g.group_id)
            .bind(&g.permission)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_rejects_unsafe_values() {
        let a = Appearance {
            logo_image_url: "javascript:alert(1)".into(),
            accent: "red; background: url(x)".into(),
            column_count: 99,
            custom_css: "a{}</style><script>".into(),
            ..Default::default()
        }
        .normalized();
        assert!(a.logo_image_url.is_empty());
        assert!(a.accent.is_empty());
        assert_eq!(a.column_count, 24);
        assert!(!a.custom_css.contains("</style"));
    }

    #[test]
    fn glass_follows_the_scene_unless_a_board_chose_its_own() {
        let stored = |json: &str| {
            serde_json::from_str::<Appearance>(json)
                .unwrap()
                .normalized()
        };
        // Saved before scenes had their own glass: the old defaults, which nobody chose.
        let a = stored(r#"{"blur": 18, "glass": 22, "dim": 10}"#);
        assert_eq!((a.blur, a.glass, a.dim), (None, None, None));
        // A board that changed any of them keeps all three.
        let a = stored(r#"{"blur": 18, "glass": 40, "dim": 10}"#);
        assert_eq!((a.blur, a.glass, a.dim), (Some(18), Some(40), Some(10)));
        let a = stored(r#"{"blur": 99, "glass": -5}"#);
        assert_eq!((a.blur, a.glass, a.dim), (Some(40), Some(0), None));
        assert_eq!(stored("{}").blur, None);
    }

    fn item(id: &str, section: &str, x: u32, y: u32, w: u32, h: u32) -> Item {
        Item {
            id: id.into(),
            section_id: section.into(),
            kind: "clock".into(),
            options: Value::Null,
            advanced_options: Value::Null,
            x,
            y,
            w,
            h,
            integration_ids: vec![],
        }
    }

    #[test]
    fn finds_the_first_free_spot() {
        let items = [
            item("a", "s", 0, 0, 2, 2),
            item("b", "s", 2, 0, 2, 4),
            item("c", "other", 4, 0, 2, 2),
        ];
        assert_eq!(free_spot(&items, "s", 2, 2, 10, None), (4, 0));
        assert_eq!(free_spot(&items, "s", 2, 2, 4, None), (0, 2));
        assert_eq!(free_spot(&items, "s", 4, 2, 4, None), (0, 4));
        // Moving an item ignores where it is now.
        assert_eq!(free_spot(&items, "s", 2, 2, 4, Some("a")), (0, 0));
    }

    #[test]
    fn board_names_are_url_safe() {
        assert!(valid_name("home-lab_2").is_ok());
        assert!(valid_name("my board").is_err());
        assert!(valid_name("").is_err());
    }
}
