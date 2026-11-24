//! The "stockPrice" widget: a stock's price and its recent history, from Yahoo Finance's public
//! chart API (as Homarr does).

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};

use crate::integrations::{self, Error};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub const RANGES: &[(&str, &str)] = &[
    ("1d", "1 day"),
    ("5d", "5 days"),
    ("1mo", "1 month"),
    ("3mo", "3 months"),
    ("6mo", "6 months"),
    ("ytd", "Year to date"),
    ("1y", "1 year"),
    ("2y", "2 years"),
    ("5y", "5 years"),
    ("10y", "10 years"),
    ("max", "Max"),
];

pub const INTERVALS: &[(&str, &str)] = &[
    ("5m", "5 minutes"),
    ("15m", "15 minutes"),
    ("30m", "30 minutes"),
    ("1h", "1 hour"),
    ("1d", "1 day"),
    ("5d", "5 days"),
    ("1wk", "1 week"),
    ("1mo", "1 month"),
];

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("stockPrice", "Stock price", "stats")
            .describe("The current price of a stock, with its recent history.")
            .size(1, 1)
            .refresh(600)
            .opt(Opt::text("stock", "Stock symbol", "AAPL"))
            .opt(Opt::select("timeRange", "Time range", "1mo", RANGES))
            .opt(Opt::select(
                "timeInterval",
                "Time interval",
                "1d",
                INTERVALS,
            ))
            .opt(Opt::switch("showDetails", "Show details", true).help(
                "Show the name, change and time range. Turn off for just the symbol and price.",
            )),
    );
    r.data.insert("stockPrice", |c| Box::pin(data(c)));
}

/// Ticker symbols: letters, digits and . - ^ = (indices like ^GSPC, currencies like EURUSD=X).
fn valid_symbol(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'^' | b'='))
}

pub fn chart_url(symbol: &str, range: &str, interval: &str) -> String {
    let symbol = symbol.replace('^', "%5E").replace('=', "%3D");
    format!(
        "https://query1.finance.yahoo.com/v8/finance/chart/{symbol}?range={range}&interval={interval}"
    )
}

/// Homarr's mapping: closing prices without gaps, the previous close (or the first price, or 1).
pub fn parse(v: &Value) -> Result<Value, String> {
    if let Some(desc) = v["error"]["description"]
        .as_str()
        .or_else(|| v["chart"]["error"]["description"].as_str())
    {
        return Err(desc.to_string());
    }
    let results = v["chart"]["result"]
        .as_array()
        .ok_or("Yahoo Finance sent something unexpected.")?;
    let [first] = results.as_slice() else {
        return Err(if results.is_empty() {
            "Yahoo Finance knows no such symbol.".into()
        } else {
            "Yahoo Finance sent several results.".into()
        });
    };
    let prices: Vec<f64> = first["indicators"]["quote"][0]["close"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_f64)
        .collect();
    let meta = &first["meta"];
    let symbol = meta["symbol"]
        .as_str()
        .ok_or("Yahoo Finance sent no symbol.")?;
    let previous = meta["previousClose"]
        .as_f64()
        .or_else(|| prices.first().copied())
        .unwrap_or(1.0);
    Ok(json!({
        "priceHistory": prices,
        "previousClose": previous,
        "symbol": symbol,
        "shortName": meta["shortName"].as_str().or_else(|| meta["longName"].as_str()).unwrap_or(symbol),
    }))
}

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let symbol = c.opt_str("stock").trim().to_uppercase();
    if !valid_symbol(&symbol) {
        return Err("Enter a stock symbol, like AAPL.".into());
    }
    let pick = |key: &str, list: &[(&str, &str)], fallback: &'static str| -> String {
        let v = c.opt_str(key);
        if list.iter().any(|(k, _)| *k == v) {
            v.to_string()
        } else {
            fallback.to_string()
        }
    };
    let (range, interval) = (
        pick("timeRange", RANGES, "1mo"),
        pick("timeInterval", INTERVALS, "1d"),
    );
    let url = chart_url(&symbol, &range, &interval);
    let client = c.st.client.clone();
    let key = format!("stock:{symbol}:{range}:{interval}");
    let v: Value = integrations::cached(key, Duration::from_secs(300), async move {
        // Yahoo answers unknown symbols with 404 and an error body; read the body either way.
        let res = client.get(url).send().await?;
        res.json::<Value>().await.map_err(Error::from)
    })
    .await
    .map_err(|e| format!("Can't load the stock price: {e}"))?;
    parse(&v)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn parses_a_chart() {
        let v = json!({ "chart": { "result": [{
            "meta": { "symbol": "AAPL", "shortName": "Apple Inc.", "previousClose": 190.5 },
            "indicators": { "quote": [{ "close": [189.0, null, 191.25, 192.0] }] }
        }], "error": null } });
        let p = super::parse(&v).unwrap();
        assert_eq!(p["priceHistory"], json!([189.0, 191.25, 192.0]));
        assert_eq!(p["previousClose"], 190.5);
        assert_eq!(p["shortName"], "Apple Inc.");
    }

    #[test]
    fn falls_back_and_reports_errors() {
        let v = json!({ "chart": { "result": [{ "meta": { "symbol": "X", "shortName": "X" }, "indicators": { "quote": [{ "close": [5.0, 6.0] }] } }] } });
        assert_eq!(super::parse(&v).unwrap()["previousClose"], 5.0);
        let err = json!({ "chart": { "result": null, "error": { "code": "Not Found", "description": "No data found, symbol may be delisted" } } });
        assert_eq!(
            super::parse(&err).unwrap_err(),
            "No data found, symbol may be delisted"
        );
        assert!(
            super::valid_symbol("^GSPC")
                && super::valid_symbol("EURUSD=X")
                && !super::valid_symbol("A/B")
        );
        assert!(super::chart_url("^GSPC", "1d", "5m").contains("/%5EGSPC?range=1d&interval=5m"));
    }
}
