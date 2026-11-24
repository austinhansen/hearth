//! The "thingport-activityHeatmap" widget: a year of imports, downloads and slicer opens, drawn
//! like GitHub's contribution graph. Ported from Homarr's widgets/src/thingport/activity-heatmap.

use std::sync::Arc;
use std::time::Duration;

use chrono::{Datelike, Duration as Days, Local, NaiveDate};
use serde_json::{Value, json};

use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef, to_value};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new(
            "thingport-activityHeatmap",
            "Thingport activity heatmap",
            "calendar",
        )
        .describe("A year of imports, downloads and slicer opens from your Thingport profile.")
        .integrations(&["thingport"])
        .max_integrations(1)
        .size(6, 2)
        .refresh(900)
        .opt(Opt::switch("showTitle", "Show the title", false))
        .opt(Opt::select(
            "weekStart",
            "First day of the week",
            "sunday",
            &[("sunday", "Sunday"), ("monday", "Monday")],
        ))
        .opt(Opt::switch("showTotal", "Show total", true))
        .opt(Opt::switch("showLegend", "Show legend", true)),
    );
    r.data
        .insert("thingport-activityHeatmap", |c| Box::pin(data(c)));
    r.actions
        .insert("thingport-activityHeatmap", |c, p| Box::pin(action(c, p)));
}

/// The last 12 months up to and including `today`.
pub fn last_year(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    let year_ago = NaiveDate::from_ymd_opt(today.year() - 1, today.month(), today.day())
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(today.year() - 1, 3, 1).unwrap());
    (year_ago + Days::days(1), today)
}

fn range_for(year: Option<i32>) -> (NaiveDate, NaiveDate, NaiveDate, Option<i32>) {
    let today = Local::now().date_naive();
    // This year is the default view, the last 12 months, as on Thingport.
    match year.filter(|y| *y != today.year()).and_then(|y| {
        Some((
            y,
            NaiveDate::from_ymd_opt(y, 1, 1)?,
            NaiveDate::from_ymd_opt(y, 12, 31)?,
        ))
    }) {
        Some((y, from, to)) => (from, to, today, Some(y)),
        None => {
            let (from, to) = last_year(today);
            (from, to, today, None)
        }
    }
}

async fn load(c: &WidgetCtx, year: Option<i32>) -> Result<Value, String> {
    let (from, to, today, year) = range_for(year);
    let tz = std::env::var("TZ")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "UTC".into());
    let args = json!({ "from": from.to_string(), "to": to.to_string(), "timeZone": tz });
    let key = format!("thingport:activity:{from}:{to}");
    let results =
        super::thingport_librarystats::extra(c, "activity", args, &key, Duration::from_secs(900))
            .await;
    Ok(
        json!({ "from": from.to_string(), "to": to.to_string(), "today": today.to_string(), "year": year, "results": to_value(results)? }),
    )
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    load(&c, None).await
}

/// `{ year }` loads that calendar year (null for the last 12 months). Read-only, so anyone who
/// can see the board may ask.
async fn action(c: Arc<WidgetCtx>, p: Value) -> Result<Value, String> {
    let year = p["year"]
        .as_i64()
        .and_then(|y| i32::try_from(y).ok())
        .filter(|y| (1970..=9999).contains(y));
    load(&c, year).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_twelve_months() {
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd).unwrap();
        assert_eq!(last_year(d(2026, 5, 10)), (d(2025, 5, 11), d(2026, 5, 10)));
        assert_eq!(last_year(d(2028, 2, 29)), (d(2027, 3, 2), d(2028, 2, 29)));
    }
}
