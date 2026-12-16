//! Widgets: what an item on a board shows. Each kind lives in its own module, which
//! registers a definition (name, size, options, accepted integrations) and, if it needs
//! the server, a data loader and an action handler. The matching renderer is
//! `static/widgets/<kind>.js`.
//!
//! Kinds and option keys follow Homarr's (packages/widgets/src), so the two stay easy to
//! compare.

pub mod kinds;
pub mod values;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use futures::future::join_all;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::auth::Viewer;
use crate::integrations::{self, BoxFut, Ctx};
use crate::permissions::Access;
use crate::web::AppState;

// --- definitions -------------------------------------------------------------------------

/// Grid rows are half as tall as a column is wide, so items can be 1, 1½, 2... cells tall.
/// Item heights and `y` positions are stored in rows. Keep in step with static/board.js.
pub const ROWS_PER_CELL: u32 = 2;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WidgetDef {
    pub kind: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// Icon name in the client's icon set (see static/icons.js).
    pub icon: &'static str,
    /// Integration kinds this widget can show. Empty for widgets that use none.
    pub integrations: Vec<&'static str>,
    pub integrations_required: bool,
    pub max_integrations: Option<usize>,
    /// Default and minimum size as (columns, rows). Definitions give heights in square cells
    /// (`.size(2, 2)` is a square); the grid stores them in rows of half a cell, see [`ROWS_PER_CELL`].
    pub size: (u32, u32),
    pub min_size: (u32, u32),
    /// How often the board refreshes server data, in seconds. 0 means no server data.
    pub refresh: u32,
    /// People can change `refresh` with the [`REFRESH_INTERVAL`] option (see
    /// [`WidgetDef::refresh_interval`]); the board then polls at the option's value.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub refresh_option: bool,
    pub options: Vec<Opt>,
    /// Rewrites options saved under older keys or values before they're resolved, since
    /// resolving drops keys the definition no longer has.
    #[serde(skip)]
    pub migrate: Option<MigrateFn>,
}

/// Moves options saved in an older shape to the current keys (see [`WidgetDef::migrate`]).
pub type MigrateFn = fn(&mut Map<String, Value>);

/// The option that sets how often a polling widget refreshes, in seconds (Homarr's
/// `refreshInterval`, from createWidgetRefreshIntervalOptions).
pub const REFRESH_INTERVAL: &str = "refreshInterval";
/// The shortest and longest refresh intervals people can choose, in seconds.
pub const REFRESH_RANGE: (u32, u32) = (5, 3600);

impl WidgetDef {
    pub fn new(kind: &'static str, name: &'static str, icon: &'static str) -> Self {
        WidgetDef {
            kind,
            name,
            description: "",
            icon,
            integrations: Vec::new(),
            integrations_required: false,
            max_integrations: None,
            size: (2, 2 * ROWS_PER_CELL),
            min_size: (1, ROWS_PER_CELL),
            refresh: 0,
            refresh_option: false,
            options: Vec::new(),
            migrate: None,
        }
    }
    pub fn migrate(mut self, f: MigrateFn) -> Self {
        self.migrate = Some(f);
        self
    }
    pub fn describe(mut self, d: &'static str) -> Self {
        self.description = d;
        self
    }
    /// Default size, `h` in square cells.
    pub fn size(mut self, w: u32, h: u32) -> Self {
        self.size = (w, h * ROWS_PER_CELL);
        self
    }
    /// Minimum size, `h` in square cells.
    pub fn min(mut self, w: u32, h: u32) -> Self {
        self.min_size = (w, h * ROWS_PER_CELL);
        self
    }
    pub fn refresh(mut self, secs: u32) -> Self {
        self.refresh = secs;
        self
    }
    /// Refresh every `default_secs`, and let people change it with a [`REFRESH_INTERVAL`]
    /// option, added last in the form by [`Registry::add`].
    pub fn refresh_interval(mut self, default_secs: u32) -> Self {
        self.refresh = default_secs;
        self.refresh_option = true;
        self
    }
    /// Accept these integration kinds (and require at least one).
    pub fn integrations(mut self, kinds: &[&'static str]) -> Self {
        self.integrations = kinds.to_vec();
        self.integrations_required = true;
        self
    }
    /// Accept every integration in these categories.
    pub fn integration_categories(mut self, categories: &[&str]) -> Self {
        self.integrations = integrations::defs::DEFS
            .iter()
            .filter(|d| d.categories.iter().any(|c| categories.contains(c)))
            .map(|d| d.kind)
            .collect();
        self.integrations_required = true;
        self
    }
    pub fn optional_integrations(mut self) -> Self {
        self.integrations_required = false;
        self
    }
    pub fn max_integrations(mut self, n: usize) -> Self {
        self.max_integrations = Some(n);
        self
    }
    pub fn opt(mut self, o: Opt) -> Self {
        self.options.push(o);
        self
    }
    pub fn opts(mut self, os: impl IntoIterator<Item = Opt>) -> Self {
        self.options.extend(os);
        self
    }

    /// Options as saved, with defaults filled in and unknown keys dropped.
    pub fn resolve_options(&self, saved: &Value) -> Value {
        let migrated;
        let saved = match (self.migrate, saved) {
            (Some(f), Value::Object(m)) => {
                let mut m = m.clone();
                f(&mut m);
                migrated = Value::Object(m);
                &migrated
            }
            _ => saved,
        };
        let mut out = Map::new();
        for o in &self.options {
            let v = saved
                .get(o.key)
                .filter(|v| !v.is_null())
                .cloned()
                .unwrap_or_else(|| o.default.clone());
            out.insert(o.key.to_string(), v);
        }
        Value::Object(out)
    }
}

/// One option in a widget's settings form.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opt {
    pub key: &'static str,
    pub label: &'static str,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub help: &'static str,
    pub default: Value,
    #[serde(flatten)]
    pub input: Input,
    /// Show only while another option allows it: `"key"` while that switch is on,
    /// `"key=value"` / `"key!=value"` while that select has (or hasn't) that value. Join
    /// several with `&` for all of them at once (`"mode!=custom&grouped"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<&'static str>,
    /// Not in the settings form: the widget sets it itself (a table's column layout, …).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

#[derive(Serialize)]
#[serde(tag = "input", rename_all = "camelCase")]
pub enum Input {
    Switch,
    Text,
    Textarea,
    Number {
        min: f64,
        max: f64,
        step: f64,
    },
    Slider {
        min: f64,
        max: f64,
        step: f64,
    },
    Select {
        choices: Vec<(String, String)>,
    },
    MultiSelect {
        choices: Vec<(String, String)>,
    },
    /// Some of the choices, in an order people arrange (Homarr's sortableItemList).
    OrderedMultiSelect {
        choices: Vec<(String, String)>,
    },
    /// A list of free-text values (feed URLs, …).
    MultiText,
    /// A place, picked by name: `{ name, latitude, longitude }`.
    Location,
    /// One app from the catalogue (its id).
    App,
    /// An ordered list of apps (ids), and direct links stored as `url:<href>`.
    Apps,
    /// An IANA time zone name.
    Timezone,
    /// A list of up to `max` dated events, each
    /// `{ id, label, targetUtc, timeZone, startUtc?, recurrence: "none" | "yearly" }`
    /// (Homarr's dateTimeEventList). The kind's `clean` checks them.
    DateTimeEventList {
        max: usize,
    },
    /// A JSON value edited as text. `check` names a client-side check that renderers
    /// register (`Hearth.jsonChecks[check]`); the server checks with the kind's `clean`.
    Json {
        check: &'static str,
    },
}

impl Opt {
    fn new(key: &'static str, label: &'static str, input: Input, default: Value) -> Self {
        Opt {
            key,
            label,
            help: "",
            default,
            input,
            when: None,
            hidden: false,
        }
    }
    pub fn switch(key: &'static str, label: &'static str, default: bool) -> Self {
        Self::new(key, label, Input::Switch, json!(default))
    }
    pub fn text(key: &'static str, label: &'static str, default: &str) -> Self {
        Self::new(key, label, Input::Text, json!(default))
    }
    pub fn textarea(key: &'static str, label: &'static str, default: &str) -> Self {
        Self::new(key, label, Input::Textarea, json!(default))
    }
    pub fn number(
        key: &'static str,
        label: &'static str,
        default: f64,
        min: f64,
        max: f64,
    ) -> Self {
        Self::new(
            key,
            label,
            Input::Number {
                min,
                max,
                step: 1.0,
            },
            json!(default),
        )
    }
    pub fn slider(
        key: &'static str,
        label: &'static str,
        default: f64,
        min: f64,
        max: f64,
        step: f64,
    ) -> Self {
        Self::new(key, label, Input::Slider { min, max, step }, json!(default))
    }
    pub fn select(
        key: &'static str,
        label: &'static str,
        default: &str,
        choices: &[(&str, &str)],
    ) -> Self {
        let choices = choices
            .iter()
            .map(|(v, l)| (v.to_string(), l.to_string()))
            .collect();
        Self::new(key, label, Input::Select { choices }, json!(default))
    }
    pub fn multi_select(
        key: &'static str,
        label: &'static str,
        default: &[&str],
        choices: &[(&str, &str)],
    ) -> Self {
        let choices = choices
            .iter()
            .map(|(v, l)| (v.to_string(), l.to_string()))
            .collect();
        Self::new(key, label, Input::MultiSelect { choices }, json!(default))
    }
    /// Like [`Opt::multi_select`], but the chosen values keep the order people put them in.
    pub fn ordered_multi_select(
        key: &'static str,
        label: &'static str,
        default: &[&str],
        choices: &[(&str, &str)],
    ) -> Self {
        let choices = choices
            .iter()
            .map(|(v, l)| (v.to_string(), l.to_string()))
            .collect();
        Self::new(
            key,
            label,
            Input::OrderedMultiSelect { choices },
            json!(default),
        )
    }
    pub fn multi_text(key: &'static str, label: &'static str) -> Self {
        Self::new(key, label, Input::MultiText, json!([]))
    }
    pub fn location(key: &'static str, label: &'static str) -> Self {
        Self::new(
            key,
            label,
            Input::Location,
            json!({ "name": "Paris", "latitude": 48.85341, "longitude": 2.3488 }),
        )
    }
    pub fn app(key: &'static str, label: &'static str) -> Self {
        Self::new(key, label, Input::App, Value::Null)
    }
    pub fn apps(key: &'static str, label: &'static str) -> Self {
        Self::new(key, label, Input::Apps, json!([]))
    }
    pub fn timezone(key: &'static str, label: &'static str, default: &str) -> Self {
        Self::new(key, label, Input::Timezone, json!(default))
    }
    pub fn date_time_event_list(key: &'static str, label: &'static str, max: usize) -> Self {
        Self::new(key, label, Input::DateTimeEventList { max }, json!([]))
    }
    pub fn json(
        key: &'static str,
        label: &'static str,
        check: &'static str,
        default: Value,
    ) -> Self {
        Self::new(key, label, Input::Json { check }, default)
    }
    pub fn help(mut self, h: &'static str) -> Self {
        self.help = h;
        self
    }
    /// Show this option only while `condition` holds (see [`Opt::when`](Opt#structfield.when)).
    pub fn when(mut self, condition: &'static str) -> Self {
        self.when = Some(condition);
        self
    }
    pub fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }
    /// Homarr's hidden `columnOrder` and `columnWidths`: a table's column layout as people
    /// arrange it in the widget (static/widgets/_table.js), as JSON text.
    pub fn table_layout() -> [Self; 2] {
        [
            Self::text("columnOrder", "Column order", "")
                .help("A JSON list of column keys, in order.")
                .hidden(),
            Self::text("columnWidths", "Column widths", "")
                .help("A JSON object of column keys and widths in pixels.")
                .hidden(),
        ]
    }
}

// --- running a widget ------------------------------------------------------------------------

/// An integration attached to the item being loaded.
pub struct Attached {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub ctx: Ctx,
    /// May this viewer act on it (pause downloads, toggle blocking, …)?
    pub interact: bool,
}

/// Everything a widget's data loader or action handler gets.
pub struct WidgetCtx {
    pub st: Arc<AppState>,
    pub viewer: Viewer,
    /// The saved item, when there is one (previews of unsaved items have none).
    pub item_id: Option<String>,
    #[allow(dead_code)]
    pub board_id: String,
    pub board_access: Access,
    /// Options with defaults applied.
    pub options: Value,
    pub integrations: Vec<Attached>,
}

/// One integration's part of a widget's data: the result or what went wrong.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PerIntegration<T: Serialize> {
    pub integration: IntegrationRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationRef {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub interact: bool,
}

impl WidgetCtx {
    pub fn opt_bool(&self, key: &str) -> bool {
        self.options[key].as_bool().unwrap_or(false)
    }
    pub fn opt_f64(&self, key: &str) -> f64 {
        self.options[key].as_f64().unwrap_or(0.0)
    }
    pub fn opt_str(&self, key: &str) -> &str {
        self.options[key].as_str().unwrap_or("")
    }

    /// A cache lifetime no longer than the item's refresh interval, so a short interval
    /// fetches fresh data each time.
    pub fn cache_ttl(&self, ttl: Duration) -> Duration {
        cache_ttl(&self.options, ttl)
    }

    /// Run `f` for each attached integration that has the capability in `map`, all at once,
    /// caching each result for `ttl`. `cache_key` distinguishes different arguments.
    pub async fn each<F, T>(
        &self,
        map: &'static HashMap<&'static str, F>,
        cache_key: &str,
        ttl: std::time::Duration,
        call: impl Fn(&F, Ctx) -> BoxFut<T>,
    ) -> Vec<PerIntegration<T>>
    where
        T: Serialize + serde::de::DeserializeOwned,
    {
        let ttl = self.cache_ttl(ttl);
        let futs = self.integrations.iter().map(|a| {
            let r = IntegrationRef {
                id: a.id.clone(),
                name: a.name.clone(),
                kind: a.kind.clone(),
                interact: a.interact,
            };
            let fut = map.get(a.kind.as_str()).map(|f| call(f, a.ctx.clone()));
            let key = format!("{}:{cache_key}", a.id);
            async move {
                let Some(fut) = fut else {
                    return PerIntegration {
                        integration: r,
                        data: None,
                        error: Some("This integration can't show this widget.".into()),
                    };
                };
                match integrations::cached(key, ttl, fut).await {
                    Ok(d) => PerIntegration {
                        integration: r,
                        data: Some(d),
                        error: None,
                    },
                    Err(e) => PerIntegration {
                        integration: r,
                        data: None,
                        error: Some(e.to_string()),
                    },
                }
            }
        });
        join_all(futs).await
    }

    /// The attached integration an action targets, if this viewer may act on it.
    pub fn for_action(&self, integration_id: &str) -> Result<&Attached, String> {
        let a = self
            .integrations
            .iter()
            .find(|a| a.id == integration_id)
            .ok_or("That integration isn't part of this widget.")?;
        if !a.interact {
            return Err("You don't have permission to control this integration.".into());
        }
        Ok(a)
    }
}

pub type DataFn = fn(Arc<WidgetCtx>) -> futures::future::BoxFuture<'static, Result<Value, String>>;
pub type ActionFn =
    fn(Arc<WidgetCtx>, Value) -> futures::future::BoxFuture<'static, Result<Value, String>>;
/// Checks and normalizes a kind's options (defaults filled in) before they're saved.
pub type CleanFn = fn(&mut Value) -> Result<(), String>;

#[derive(Default)]
pub struct Registry {
    pub defs: Vec<WidgetDef>,
    pub data: HashMap<&'static str, DataFn>,
    pub actions: HashMap<&'static str, ActionFn>,
    pub clean: HashMap<&'static str, CleanFn>,
}

impl Registry {
    pub fn def(&self, kind: &str) -> Option<&WidgetDef> {
        self.defs.iter().find(|d| d.kind == kind)
    }
    pub fn add(&mut self, mut d: WidgetDef) {
        if d.refresh_option {
            let (min, max) = REFRESH_RANGE;
            d.options.push(
                Opt::number(
                    REFRESH_INTERVAL,
                    "Refresh interval (seconds)",
                    d.refresh.into(),
                    min.into(),
                    max.into(),
                )
                .help(
                    "How often to fetch new data. Poll slow or rate-limited services less often.",
                ),
            );
        }
        self.defs.push(d);
    }
}

pub static REGISTRY: LazyLock<Registry> = LazyLock::new(|| {
    let mut r = Registry::default();
    kinds::register_all(&mut r);
    r.defs.sort_by_key(|d| d.name);
    r
});

/// The refresh interval people chose, within [`REFRESH_RANGE`], for kinds that offer one.
pub fn refresh_interval(options: &Value) -> Option<Duration> {
    let secs = options[REFRESH_INTERVAL].as_f64()?;
    let (min, max) = REFRESH_RANGE;
    Some(Duration::from_secs(
        secs.clamp(min.into(), max.into()) as u64
    ))
}

/// `ttl`, shortened to the refresh interval in `options` if there is a shorter one.
pub fn cache_ttl(options: &Value, ttl: Duration) -> Duration {
    refresh_interval(options).map_or(ttl, |i| ttl.min(i))
}

/// Serialize any result for a widget's data.
pub fn to_value<T: Serialize>(t: T) -> Result<Value, String> {
    serde_json::to_value(t).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_builds_and_kinds_are_unique() {
        let r = &*REGISTRY;
        let mut kinds: Vec<_> = r.defs.iter().map(|d| d.kind).collect();
        kinds.sort();
        let before = kinds.len();
        kinds.dedup();
        assert_eq!(before, kinds.len(), "duplicate widget kind");
        for d in &r.defs {
            for k in &d.integrations {
                assert!(
                    integrations::def(k).is_some(),
                    "{} names unknown integration {k}",
                    d.kind
                );
            }
        }
    }

    #[test]
    fn options_resolve_with_defaults() {
        let d = WidgetDef::new("t", "T", "x")
            .opt(Opt::switch("a", "A", true))
            .opt(Opt::text("b", "B", "x"));
        let v = d.resolve_options(&json!({ "b": "y", "junk": 1 }));
        assert_eq!(v, json!({ "a": true, "b": "y" }));
    }

    #[test]
    fn polling_widgets_offer_a_refresh_interval() {
        // Homarr's defaults (refresh-interval.ts callers).
        for (kind, secs) in [
            ("dnsHoleSummary", 10),
            ("dnsHoleControls", 10),
            ("dockerContainers", 30),
            ("downloads", 10),
            ("firewall", 10),
            ("healthMonitoring", 10),
            ("mediaServer", 10),
            ("mediaTranscoding", 10),
            ("systemDisks", 10),
            ("systemResources", 10),
        ] {
            let d = REGISTRY.def(kind).unwrap();
            assert!(d.refresh_option, "{kind}");
            assert_eq!(d.refresh, secs, "{kind}");
            // Last in the form, as an advanced setting.
            let o = d.options.last().unwrap();
            assert_eq!(o.key, REFRESH_INTERVAL, "{kind}");
            assert_eq!(o.default, json!(f64::from(secs)), "{kind}");
            assert_eq!(
                d.resolve_options(&json!({}))[REFRESH_INTERVAL],
                json!(f64::from(secs))
            );
        }
        let shown = serde_json::to_value(REGISTRY.def("downloads").unwrap()).unwrap();
        assert_eq!(shown["refreshOption"], true);
        let clock = serde_json::to_value(REGISTRY.def("clock").unwrap()).unwrap();
        assert!(clock.get("refreshOption").is_none());
    }

    #[test]
    fn cache_lifetimes_follow_the_refresh_interval() {
        let s = Duration::from_secs;
        assert_eq!(refresh_interval(&json!({})), None);
        assert_eq!(
            refresh_interval(&json!({ REFRESH_INTERVAL: 1 })),
            Some(s(5))
        );
        assert_eq!(
            refresh_interval(&json!({ REFRESH_INTERVAL: 99999 })),
            Some(s(3600))
        );
        assert_eq!(cache_ttl(&json!({}), s(15)), s(15));
        assert_eq!(cache_ttl(&json!({ REFRESH_INTERVAL: 6 }), s(15)), s(6));
        // A longer interval keeps the loader's own lifetime.
        assert_eq!(cache_ttl(&json!({ REFRESH_INTERVAL: 60 }), s(15)), s(15));
    }

    #[test]
    fn table_layouts_are_hidden_options() {
        for kind in [
            "downloads",
            "dockerContainers",
            "beszelSystemTable",
            "wazuh",
        ] {
            let d = REGISTRY.def(kind).unwrap();
            let shown = serde_json::to_value(&d.options).unwrap();
            for key in ["columnOrder", "columnWidths"] {
                let o = shown
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|o| o["key"] == key)
                    .unwrap_or_else(|| panic!("{kind} lacks {key}"));
                assert_eq!(o["hidden"], true, "{kind}.{key}");
                assert_eq!(o["default"], "");
            }
        }
        // Options people see in the form don't say "hidden" at all.
        let weather = serde_json::to_value(&REGISTRY.def("weather").unwrap().options).unwrap();
        assert!(
            weather
                .as_array()
                .unwrap()
                .iter()
                .all(|o| o.get("hidden").is_none())
        );
    }
}
