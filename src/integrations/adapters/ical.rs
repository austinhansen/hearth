//! iCal: events from a calendar feed (the `url` secret).
//! Ported from Homarr's ical/ical-integration.ts, which uses ical.js. Hearth has no iCal
//! dependency, so this file holds a small RFC 5545 reader: line unfolding, components and
//! properties, DATE / DATE-TIME values (UTC, floating and TZID resolved through the feed's
//! VTIMEZONE blocks), DURATION, RRULE (FREQ, INTERVAL, COUNT, UNTIL, BYMONTH, BYMONTHDAY,
//! BYDAY with ordinals, BYSETPOS, WKST), RDATE, EXDATE and RECURRENCE-ID overrides.
//! Nextcloud reuses it for CalDAV objects.

use std::collections::{HashMap, HashSet};

use chrono::{
    DateTime, Datelike, Duration, Months, NaiveDate, NaiveDateTime, NaiveTime, Utc, Weekday,
};

use crate::integrations::*;

pub fn register(r: &mut Registry) {
    r.test.insert("ical", |c| Box::pin(test(c)));
    r.calendar.insert("ical", |c, q| Box::pin(calendar(c, q)));
}

/// Caps the walk so a high frequency rule on an untrusted feed can't hang the request.
const MAX_OCCURRENCE_ITERATIONS: usize = 100_000;

fn feed_url(c: &Ctx) -> R<String> {
    let url = c.secret("url")?.trim();
    Ok(match url.strip_prefix("webcal://") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    })
}

async fn fetch(c: &Ctx) -> R<String> {
    let url = feed_url(c)?;
    c.text(c.client.get(url)).await
}

async fn test(c: Ctx) -> R<()> {
    let text = fetch(&c).await?;
    let cal = parse(&text).ok_or_else(|| Error::Parse("not an iCal calendar".into()))?;
    if cal.all("VEVENT").next().is_none() {
        return Err(Error::Other(
            "The calendar has no events. Check the feed address.".into(),
        ));
    }
    Ok(())
}

async fn calendar(c: Ctx, q: CalendarQuery) -> R<Vec<CalendarEvent>> {
    let text = fetch(&c).await?;
    let cal = parse(&text).ok_or_else(|| Error::Parse("not an iCal calendar".into()))?;
    Ok(occurrences(&cal, q.start, q.end)
        .into_iter()
        .map(|o| CalendarEvent {
            title: o.summary,
            description: o.description,
            start_date: o.start,
            end_date: Some(o.end),
            is_all_day: o.all_day,
            location: o.location,
            indicator_color: "red".into(),
            ..Default::default()
        })
        .collect())
}

// --- components and properties ---------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Prop {
    pub name: String,
    pub params: Vec<(String, String)>,
    pub value: String,
}

impl Prop {
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Debug, Clone, Default)]
pub struct Component {
    pub name: String,
    pub props: Vec<Prop>,
    pub children: Vec<Component>,
}

impl Component {
    pub fn prop(&self, name: &str) -> Option<&Prop> {
        self.props.iter().find(|p| p.name == name)
    }
    pub fn props<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Prop> + 'a {
        self.props.iter().filter(move |p| p.name == name)
    }
    /// Text value, unescaped; None when missing or empty.
    pub fn text(&self, name: &str) -> Option<String> {
        self.prop(name)
            .map(|p| unescape(&p.value))
            .filter(|s| !s.is_empty())
    }
    /// Every descendant component with this name.
    pub fn all<'a>(&'a self, name: &'a str) -> Box<dyn Iterator<Item = &'a Component> + 'a> {
        Box::new(self.children.iter().flat_map(move |c| {
            let me: Box<dyn Iterator<Item = &'a Component> + 'a> = if c.name == name {
                Box::new(std::iter::once(c))
            } else {
                Box::new(std::iter::empty())
            };
            me.chain(c.all(name))
        }))
    }
}

/// Parse iCalendar text into a root component whose children are the top-level components
/// (normally one VCALENDAR). None when no BEGIN line is found.
pub fn parse(text: &str) -> Option<Component> {
    // Unfold: a line starting with a space or tab continues the previous one.
    let mut lines: Vec<String> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        if !raw.trim().is_empty() {
            lines.push(raw.to_string());
        }
    }
    let mut stack = vec![Component {
        name: String::new(),
        ..Default::default()
    }];
    let mut saw_begin = false;
    for line in lines {
        let Some(p) = parse_line(&line) else { continue };
        match p.name.as_str() {
            "BEGIN" => {
                saw_begin = true;
                stack.push(Component {
                    name: p.value.trim().to_ascii_uppercase(),
                    ..Default::default()
                });
            }
            "END" => {
                if stack.len() > 1 {
                    let done = stack.pop().unwrap();
                    stack.last_mut().unwrap().children.push(done);
                }
            }
            _ => stack.last_mut().unwrap().props.push(p),
        }
    }
    // Close anything left open (truncated feeds).
    while stack.len() > 1 {
        let done = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(done);
    }
    saw_begin.then(|| stack.pop().unwrap())
}

fn parse_line(line: &str) -> Option<Prop> {
    // The value starts at the first colon outside quotes.
    let mut in_quotes = false;
    let mut split = None;
    for (i, ch) in line.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => {
                split = Some(i);
                break;
            }
            _ => {}
        }
    }
    let i = split?;
    let (head, value) = (&line[..i], &line[i + 1..]);
    let mut parts = Vec::new();
    let mut cur = String::new();
    in_quotes = false;
    for ch in head.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ';' if !in_quotes => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    parts.push(cur);
    let mut parts = parts.into_iter();
    let name = parts.next()?.trim().to_ascii_uppercase();
    if name.is_empty() {
        return None;
    }
    let params = parts
        .filter_map(|p| {
            p.split_once('=')
                .map(|(k, v)| (k.trim().to_ascii_uppercase(), v.to_string()))
        })
        .collect();
    Some(Prop {
        name,
        params,
        value: value.to_string(),
    })
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

// --- time zones ----------------------------------------------------------------------------

/// A VTIMEZONE reduced to its UTC offset changes, in local time.
#[derive(Debug, Clone, Default)]
struct Zone {
    initial: i64,
    /// (local onset, offset in seconds east of UTC), sorted.
    transitions: Vec<(NaiveDateTime, i64)>,
}

impl Zone {
    fn offset_at(&self, local: NaiveDateTime) -> i64 {
        let i = self.transitions.partition_point(|(t, _)| *t <= local);
        if i == 0 {
            self.initial
        } else {
            self.transitions[i - 1].1
        }
    }
}

fn parse_offset(s: &str) -> Option<i64> {
    let s = s.trim();
    let (sign, rest) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => (1, s),
    };
    if rest.len() < 4 || !rest.is_ascii() {
        return None;
    }
    let h: i64 = rest[0..2].parse().ok()?;
    let m: i64 = rest[2..4].parse().ok()?;
    let sec: i64 = if rest.len() >= 6 {
        rest[4..6].parse().ok()?
    } else {
        0
    };
    Some(sign * (h * 3600 + m * 60 + sec))
}

fn zone_from(vtz: &Component) -> Zone {
    let limit = NaiveDate::from_ymd_opt(2200, 1, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap();
    let mut transitions = Vec::new();
    let mut first: Option<(NaiveDateTime, i64)> = None;
    for obs in vtz
        .children
        .iter()
        .filter(|c| c.name == "STANDARD" || c.name == "DAYLIGHT")
    {
        let Some(to) = obs.prop("TZOFFSETTO").and_then(|p| parse_offset(&p.value)) else {
            continue;
        };
        let from = obs
            .prop("TZOFFSETFROM")
            .and_then(|p| parse_offset(&p.value))
            .unwrap_or(to);
        let Some(start) = obs
            .prop("DTSTART")
            .and_then(|p| parse_naive(&p.value))
            .map(|(t, _, _)| t)
        else {
            continue;
        };
        if first.is_none_or(|(t, _)| start < t) {
            first = Some((start, from));
        }
        match obs.prop("RRULE").and_then(|p| RRule::parse(&p.value)) {
            Some(rule) => {
                let until = rule.until.as_ref().map(|u| u.0);
                expand(start, &rule, |t| {
                    if t > limit || until.is_some_and(|u| t > u) {
                        return false;
                    }
                    transitions.push((t, to));
                    true
                });
            }
            None => transitions.push((start, to)),
        }
        for rd in obs.props("RDATE") {
            for v in rd.value.split(',') {
                if let Some((t, _, _)) = parse_naive(v) {
                    transitions.push((t, to));
                }
            }
        }
    }
    transitions.sort_by_key(|(t, _)| *t);
    Zone {
        initial: first.map(|(_, o)| o).unwrap_or(0),
        transitions,
    }
}

/// How a DATE-TIME is anchored.
#[derive(Debug, Clone, PartialEq)]
enum Anchor {
    /// A DATE value: a whole day, no time zone.
    Date,
    Utc,
    /// No zone given: read as UTC (the server has no viewer zone to apply).
    Floating,
    Tz(String),
}

/// Parse `YYYYMMDD` or `YYYYMMDDTHHMMSS[Z]`: (local time, is a date, is UTC).
fn parse_naive(v: &str) -> Option<(NaiveDateTime, bool, bool)> {
    let v = v.trim();
    if v.len() == 8 {
        let d = NaiveDate::parse_from_str(v, "%Y%m%d").ok()?;
        return Some((d.and_time(NaiveTime::MIN), true, false));
    }
    let (body, utc) = match v.strip_suffix('Z').or_else(|| v.strip_suffix('z')) {
        Some(b) => (b, true),
        None => (v, false),
    };
    let t = NaiveDateTime::parse_from_str(body, "%Y%m%dT%H%M%S").ok()?;
    Some((t, false, utc))
}

struct Zones(HashMap<String, Zone>);

impl Zones {
    fn from(cal: &Component) -> Self {
        let mut m = HashMap::new();
        for vtz in cal.all("VTIMEZONE") {
            if let Some(id) = vtz.prop("TZID") {
                m.insert(id.value.trim().to_string(), zone_from(vtz));
            }
        }
        Zones(m)
    }

    fn to_utc(&self, t: NaiveDateTime, anchor: &Anchor) -> DateTime<Utc> {
        match anchor {
            Anchor::Tz(id) => match self.zone(id) {
                Some(z) => (t - Duration::seconds(z.offset_at(t))).and_utc(),
                None => t.and_utc(),
            },
            _ => t.and_utc(),
        }
    }

    fn to_local(&self, t: DateTime<Utc>, anchor: &Anchor) -> NaiveDateTime {
        match anchor {
            Anchor::Tz(id) => match self.zone(id) {
                Some(z) => {
                    let guess = t.naive_utc() + Duration::seconds(z.offset_at(t.naive_utc()));
                    t.naive_utc() + Duration::seconds(z.offset_at(guess))
                }
                None => t.naive_utc(),
            },
            _ => t.naive_utc(),
        }
    }

    fn zone(&self, id: &str) -> Option<&Zone> {
        let id = id.trim().trim_matches('"');
        self.0.get(id).or_else(|| {
            self.0
                .iter()
                .find(|(k, _)| k.ends_with(id) || id.ends_with(k.as_str()))
                .map(|(_, z)| z)
        })
    }
}

/// A DTSTART-like property: local time and its anchor.
fn time_prop(p: &Prop) -> Option<(NaiveDateTime, Anchor)> {
    let (t, is_date, utc) = parse_naive(&p.value)?;
    let anchor = if is_date
        || p.param("VALUE")
            .is_some_and(|v| v.eq_ignore_ascii_case("DATE"))
    {
        Anchor::Date
    } else if utc {
        Anchor::Utc
    } else if let Some(tz) = p.param("TZID") {
        Anchor::Tz(tz.trim_matches('"').to_string())
    } else {
        Anchor::Floating
    };
    Some((t, anchor))
}

/// An ISO 8601 / RFC 5545 duration such as `P1D`, `PT1H30M`, `-P1W`.
pub fn parse_duration(s: &str) -> Option<Duration> {
    let s = s.trim();
    let (neg, s) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let s = s.strip_prefix('P').or_else(|| s.strip_prefix('p'))?;
    let mut total = 0i64;
    let mut n = String::new();
    for ch in s.chars() {
        match ch.to_ascii_uppercase() {
            'T' => {}
            d if d.is_ascii_digit() => n.push(d),
            unit => {
                let v: i64 = n.parse().ok()?;
                n.clear();
                total += v * match unit {
                    'W' => 604_800,
                    'D' => 86_400,
                    'H' => 3_600,
                    'M' => 60,
                    'S' => 1,
                    _ => return None,
                };
            }
        }
    }
    Some(Duration::seconds(if neg { -total } else { total }))
}

// --- recurrence rules ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Freq {
    Secondly,
    Minutely,
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Debug, Clone)]
struct RRule {
    freq: Freq,
    interval: u32,
    count: Option<usize>,
    /// UNTIL as written: (time, is a date, is UTC).
    until: Option<(NaiveDateTime, bool, bool)>,
    by_month: Vec<u32>,
    by_month_day: Vec<i32>,
    /// (ordinal, weekday); ordinal 0 means every such weekday.
    by_day: Vec<(i32, Weekday)>,
    by_set_pos: Vec<i32>,
    wkst: Weekday,
}

fn weekday(s: &str) -> Option<Weekday> {
    Some(match s {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

impl RRule {
    fn parse(s: &str) -> Option<RRule> {
        let mut r = RRule {
            freq: Freq::Daily,
            interval: 1,
            count: None,
            until: None,
            by_month: vec![],
            by_month_day: vec![],
            by_day: vec![],
            by_set_pos: vec![],
            wkst: Weekday::Mon,
        };
        let mut freq = None;
        let ints =
            |v: &str| -> Vec<i32> { v.split(',').filter_map(|x| x.trim().parse().ok()).collect() };
        for part in s.trim().split(';') {
            let Some((k, v)) = part.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    freq = Some(match v.to_ascii_uppercase().as_str() {
                        "SECONDLY" => Freq::Secondly,
                        "MINUTELY" => Freq::Minutely,
                        "HOURLY" => Freq::Hourly,
                        "DAILY" => Freq::Daily,
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => Freq::Yearly,
                        _ => return None,
                    })
                }
                "INTERVAL" => r.interval = v.parse().ok().filter(|n| *n > 0).unwrap_or(1),
                "COUNT" => r.count = v.parse().ok(),
                "UNTIL" => r.until = parse_naive(v),
                "BYMONTH" => {
                    r.by_month = ints(v)
                        .into_iter()
                        .filter(|m| (1..=12).contains(m))
                        .map(|m| m as u32)
                        .collect()
                }
                "BYMONTHDAY" => {
                    r.by_month_day = ints(v)
                        .into_iter()
                        .filter(|d| *d != 0 && d.abs() <= 31)
                        .collect()
                }
                "BYSETPOS" => r.by_set_pos = ints(v),
                "WKST" => r.wkst = weekday(&v.to_ascii_uppercase()).unwrap_or(Weekday::Mon),
                "BYDAY" => {
                    r.by_day = v
                        .split(',')
                        .filter_map(|d| {
                            let d = d.trim().to_ascii_uppercase();
                            if d.len() < 2 {
                                return None;
                            }
                            let (n, wd) = d.split_at(d.len() - 2);
                            let n = if n.is_empty() || n == "+" {
                                0
                            } else {
                                n.trim_start_matches('+').parse().ok()?
                            };
                            Some((n, weekday(wd)?))
                        })
                        .collect()
                }
                _ => {}
            }
        }
        r.freq = freq?;
        Some(r)
    }

    /// Day-level filters every candidate must pass.
    fn day_matches(&self, d: NaiveDate) -> bool {
        if !self.by_month.is_empty() && !self.by_month.contains(&d.month()) {
            return false;
        }
        if !self.by_month_day.is_empty() {
            let len = days_in_month(d.year(), d.month()) as i32;
            let day = d.day() as i32;
            if !self
                .by_month_day
                .iter()
                .any(|&n| if n > 0 { n == day } else { len + n + 1 == day })
            {
                return false;
            }
        }
        if !self.by_day.is_empty() && !self.by_day.iter().any(|(_, wd)| *wd == d.weekday()) {
            return false;
        }
        true
    }
}

fn days_in_month(y: i32, m: u32) -> u32 {
    let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap();
    let next = first + Months::new(1);
    (next - first).num_days() as u32
}

/// Days in a span (month or year) matching BYDAY entries with ordinals counted within it.
fn by_day_in(span: &[NaiveDate], by_day: &[(i32, Weekday)]) -> Vec<NaiveDate> {
    let mut out = Vec::new();
    for &(n, wd) in by_day {
        let hits: Vec<NaiveDate> = span.iter().copied().filter(|d| d.weekday() == wd).collect();
        match n {
            0 => out.extend(hits),
            n if n > 0 => out.extend(hits.get(n as usize - 1)),
            n => out.extend(
                hits.len()
                    .checked_sub((-n) as usize)
                    .and_then(|i| hits.get(i)),
            ),
        }
    }
    out
}

fn month_days(y: i32, m: u32) -> Vec<NaiveDate> {
    (1..=days_in_month(y, m))
        .filter_map(|d| NaiveDate::from_ymd_opt(y, m, d))
        .collect()
}

/// The candidate days of one period of a DAILY or longer rule, before BYSETPOS.
fn period_days(rule: &RRule, start: NaiveDate, period: NaiveDate) -> Vec<NaiveDate> {
    let month_candidates = |y: i32, m: u32| -> Vec<NaiveDate> {
        let days = month_days(y, m);
        if !rule.by_month_day.is_empty() {
            days.into_iter()
                .filter(|d| rule.day_matches_ignoring_month(*d))
                .collect()
        } else if !rule.by_day.is_empty() {
            by_day_in(&days, &rule.by_day)
        } else {
            NaiveDate::from_ymd_opt(y, m, start.day())
                .into_iter()
                .collect()
        }
    };
    let mut days = match rule.freq {
        Freq::Yearly => {
            let y = period.year();
            if !rule.by_month.is_empty() {
                rule.by_month
                    .iter()
                    .flat_map(|&m| month_candidates(y, m))
                    .collect()
            } else if !rule.by_month_day.is_empty() {
                (1..=12).flat_map(|m| month_candidates(y, m)).collect()
            } else if !rule.by_day.is_empty() {
                let all: Vec<NaiveDate> = (1..=12).flat_map(|m| month_days(y, m)).collect();
                by_day_in(&all, &rule.by_day)
            } else {
                NaiveDate::from_ymd_opt(y, start.month(), start.day())
                    .into_iter()
                    .collect()
            }
        }
        Freq::Monthly => {
            if !rule.by_month.is_empty() && !rule.by_month.contains(&period.month()) {
                vec![]
            } else {
                month_candidates(period.year(), period.month())
            }
        }
        Freq::Weekly => (0..7)
            .map(|i| period + Duration::days(i))
            .filter(|d| {
                if rule.by_day.is_empty() {
                    d.weekday() == start.weekday()
                } else {
                    rule.by_day.iter().any(|(_, wd)| *wd == d.weekday())
                }
            })
            .filter(|d| rule.by_month.is_empty() || rule.by_month.contains(&d.month()))
            .collect(),
        _ => std::iter::once(period)
            .filter(|d| rule.day_matches(*d))
            .collect(),
    };
    days.sort();
    days.dedup();
    days
}

impl RRule {
    fn day_matches_ignoring_month(&self, d: NaiveDate) -> bool {
        let len = days_in_month(d.year(), d.month()) as i32;
        let day = d.day() as i32;
        self.by_month_day
            .iter()
            .any(|&n| if n > 0 { n == day } else { len + n + 1 == day })
            && (self.by_day.is_empty() || self.by_day.iter().any(|(_, wd)| *wd == d.weekday()))
    }
}

fn apply_set_pos<T: Copy>(set: Vec<T>, pos: &[i32]) -> Vec<T> {
    if pos.is_empty() {
        return set;
    }
    let n = set.len() as i32;
    pos.iter()
        .filter_map(|&p| {
            let i = if p > 0 { p - 1 } else { n + p };
            (0..n).contains(&i).then(|| set[i as usize])
        })
        .collect()
}

/// Walk the occurrences of `rule` from `start` (in local time) in order, starting with
/// `start` itself as RFC 5545 requires. `visit` returns false to stop. COUNT and the
/// iteration cap are applied here; UNTIL is left to the caller (it needs the time zone).
fn expand(start: NaiveDateTime, rule: &RRule, mut visit: impl FnMut(NaiveDateTime) -> bool) {
    let mut emitted = 0usize;
    let mut iterations = 0usize;
    let mut emit = |t: NaiveDateTime, emitted: &mut usize| -> bool {
        if rule.count.is_some_and(|c| *emitted >= c) {
            return false;
        }
        *emitted += 1;
        visit(t)
    };
    if !emit(start, &mut emitted) {
        return;
    }
    let time = start.time();
    let step = rule.interval as i64;
    match rule.freq {
        Freq::Secondly | Freq::Minutely | Freq::Hourly => {
            let unit = match rule.freq {
                Freq::Secondly => 1,
                Freq::Minutely => 60,
                _ => 3600,
            } * step;
            let mut t = start;
            loop {
                iterations += 1;
                if iterations > MAX_OCCURRENCE_ITERATIONS {
                    return;
                }
                t += Duration::seconds(unit);
                if rule.day_matches(t.date()) && !emit(t, &mut emitted) {
                    return;
                }
            }
        }
        _ => {
            let d0 = start.date();
            let mut k: i64 = 0;
            loop {
                iterations += 1;
                if iterations > MAX_OCCURRENCE_ITERATIONS {
                    return;
                }
                let period = match rule.freq {
                    Freq::Daily => d0 + Duration::days(k * step),
                    Freq::Weekly => {
                        let back = (7 + d0.weekday().num_days_from_monday() as i64
                            - rule.wkst.num_days_from_monday() as i64)
                            % 7;
                        d0 - Duration::days(back) + Duration::weeks(k * step)
                    }
                    Freq::Monthly => match NaiveDate::from_ymd_opt(d0.year(), d0.month(), 1)
                        .and_then(|f| f.checked_add_months(Months::new((k * step) as u32)))
                    {
                        Some(d) => d,
                        None => return,
                    },
                    _ => match NaiveDate::from_ymd_opt(d0.year() + (k * step) as i32, 1, 1) {
                        Some(d) => d,
                        None => return,
                    },
                };
                k += 1;
                let days = apply_set_pos(period_days(rule, d0, period), &rule.by_set_pos);
                for d in days {
                    let t = d.and_time(time);
                    if t <= start {
                        continue;
                    }
                    if !emit(t, &mut emitted) {
                        return;
                    }
                }
                // Stop walking periods that can't produce anything (e.g. FEB 30).
                if period.year() > 9000 {
                    return;
                }
            }
        }
    }
}

// --- events --------------------------------------------------------------------------------

/// One occurrence of an event, ready to map to a CalendarEvent.
#[derive(Debug, Clone)]
pub struct Occurrence {
    pub summary: String,
    pub description: Option<String>,
    pub location: Option<String>,
    pub color: Option<String>,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub all_day: bool,
}

struct Event<'a> {
    comp: &'a Component,
    uid: String,
    start: NaiveDateTime,
    anchor: Anchor,
    length: Duration,
}

impl<'a> Event<'a> {
    fn from(comp: &'a Component, zones: &Zones) -> Option<Self> {
        let (start, anchor) = time_prop(comp.prop("DTSTART")?)?;
        let length = if let Some((end, end_anchor)) = comp.prop("DTEND").and_then(time_prop) {
            zones.to_utc(end, &end_anchor) - zones.to_utc(start, &anchor)
        } else if let Some(d) = comp.prop("DURATION").and_then(|p| parse_duration(&p.value)) {
            d
        } else if anchor == Anchor::Date {
            Duration::days(1)
        } else {
            Duration::zero()
        };
        Some(Event {
            comp,
            uid: comp.text("UID").unwrap_or_default(),
            start,
            anchor,
            length,
        })
    }

    fn occurrence(&self, start: DateTime<Utc>) -> Occurrence {
        Occurrence {
            summary: self.comp.text("SUMMARY").unwrap_or_default(),
            description: self.comp.text("DESCRIPTION"),
            location: self.comp.text("LOCATION"),
            color: self.comp.text("COLOR"),
            start,
            end: start + self.length.max(Duration::zero()),
            all_day: self.anchor == Anchor::Date,
        }
    }
}

fn in_window(o: &Occurrence, start: DateTime<Utc>, end: DateTime<Utc>) -> bool {
    !(o.start > end || o.end < start)
}

/// Every event occurrence touching [start, end], recurring events expanded, with overrides
/// (RECURRENCE-ID) replacing the occurrence they stand for, as ical.js does for Homarr.
pub fn occurrences(cal: &Component, start: DateTime<Utc>, end: DateTime<Utc>) -> Vec<Occurrence> {
    let zones = Zones::from(cal);
    let mut masters = Vec::new();
    let mut overrides: HashMap<String, Vec<(DateTime<Utc>, Event)>> = HashMap::new();
    for comp in cal.all("VEVENT") {
        let Some(ev) = Event::from(comp, &zones) else {
            continue;
        };
        match comp.prop("RECURRENCE-ID").and_then(time_prop) {
            Some((rid, anchor)) => {
                let key = zones.to_utc(rid, &anchor);
                overrides.entry(ev.uid.clone()).or_default().push((key, ev));
            }
            None => masters.push(ev),
        }
    }

    let mut out = Vec::new();
    let mut used_overrides: HashSet<(String, DateTime<Utc>)> = HashSet::new();
    for ev in &masters {
        let rule = ev.comp.prop("RRULE").and_then(|p| RRule::parse(&p.value));
        let rdates: Vec<DateTime<Utc>> = ev
            .comp
            .props("RDATE")
            .flat_map(|p| {
                let tz = p.param("TZID").map(|t| Anchor::Tz(t.to_string()));
                p.value
                    .split(',')
                    .filter_map(|v| {
                        let (t, is_date, utc) = parse_naive(v.split('/').next()?)?;
                        let a = if utc {
                            Anchor::Utc
                        } else if is_date {
                            Anchor::Date
                        } else {
                            tz.clone().unwrap_or(ev.anchor.clone())
                        };
                        Some(zones.to_utc(t, &a))
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        if rule.is_none() && rdates.is_empty() {
            let o = ev.occurrence(zones.to_utc(ev.start, &ev.anchor));
            if in_window(&o, start, end) {
                out.push(o);
            }
            continue;
        }
        let exdates: HashSet<DateTime<Utc>> = ev
            .comp
            .props("EXDATE")
            .flat_map(|p| {
                let tz = p.param("TZID").map(|t| Anchor::Tz(t.to_string()));
                p.value
                    .split(',')
                    .filter_map(|v| {
                        let (t, is_date, utc) = parse_naive(v)?;
                        // A DATE exdate on a timed series removes that day's occurrence.
                        let t = if is_date && ev.anchor != Anchor::Date {
                            t.date().and_time(ev.start.time())
                        } else {
                            t
                        };
                        let a = if utc {
                            Anchor::Utc
                        } else {
                            tz.clone().unwrap_or(ev.anchor.clone())
                        };
                        Some(zones.to_utc(t, &a))
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        let my_overrides = overrides.get(&ev.uid);
        let mut starts: Vec<DateTime<Utc>> = Vec::new();
        match &rule {
            Some(rule) => {
                let until = rule.until.map(|(t, is_date, utc)| {
                    if is_date {
                        t.date().and_hms_opt(23, 59, 59).unwrap()
                    } else if utc {
                        zones.to_local(t.and_utc(), &ev.anchor)
                    } else {
                        t
                    }
                });
                // Occurrences can start before the window and still overlap it.
                let earliest = start - ev.length.max(Duration::zero()) - Duration::days(1);
                expand(ev.start, rule, |t| {
                    if until.is_some_and(|u| t > u) {
                        return false;
                    }
                    let utc = zones.to_utc(t, &ev.anchor);
                    if utc > end {
                        return false;
                    }
                    if utc >= earliest {
                        starts.push(utc);
                    }
                    true
                });
            }
            None => starts.push(zones.to_utc(ev.start, &ev.anchor)),
        }
        starts.extend(rdates.iter().filter(|d| **d <= end));
        starts.sort();
        starts.dedup();
        for s in starts {
            if exdates.contains(&s) {
                continue;
            }
            let replacement = my_overrides.and_then(|list| list.iter().find(|(rid, _)| *rid == s));
            let o = match replacement {
                Some((rid, ov)) => {
                    used_overrides.insert((ov.uid.clone(), *rid));
                    ov.occurrence(zones.to_utc(ov.start, &ov.anchor))
                }
                None => ev.occurrence(s),
            };
            if in_window(&o, start, end) {
                out.push(o);
            }
        }
    }
    // Overrides whose occurrence the rule no longer produces still count as events.
    for (uid, list) in &overrides {
        for (rid, ov) in list {
            if used_overrides.contains(&(uid.clone(), *rid)) {
                continue;
            }
            let o = ov.occurrence(zones.to_utc(ov.start, &ov.anchor));
            if in_window(&o, start, end) {
                out.push(o);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn utc(y: i32, m: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap()
    }

    const FEED: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n\
BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\n\
BEGIN:DAYLIGHT\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nTZNAME:CEST\r\nDTSTART:19700329T020000\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\nEND:DAYLIGHT\r\n\
BEGIN:STANDARD\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nTZNAME:CET\r\nDTSTART:19701025T030000\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\nEND:STANDARD\r\n\
END:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:single\r\nDTSTART:20260310T090000Z\r\nDTEND:20260310T100000Z\r\nSUMMARY:Dentist\\, early\r\nDESCRIPTION:Line one\\nline two that is folded\r\n  over two lines\r\nLOCATION:Main St\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:holiday\r\nDTSTART;VALUE=DATE:20260320\r\nSUMMARY:Holiday\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:weekly\r\nDTSTART;TZID=Europe/Berlin:20260302T180000\r\nDTEND;TZID=Europe/Berlin:20260302T190000\r\nRRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=6\r\nEXDATE;TZID=Europe/Berlin:20260316T180000\r\nSUMMARY:Choir\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:weekly\r\nRECURRENCE-ID;TZID=Europe/Berlin:20260323T180000\r\nDTSTART;TZID=Europe/Berlin:20260324T200000\r\nDTEND;TZID=Europe/Berlin:20260324T210000\r\nSUMMARY:Choir (moved)\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn parses_and_unfolds() {
        let cal = parse(FEED).unwrap();
        let events: Vec<_> = cal.all("VEVENT").collect();
        assert_eq!(events.len(), 4);
        assert_eq!(events[0].text("SUMMARY").unwrap(), "Dentist, early");
        assert_eq!(
            events[0].text("DESCRIPTION").unwrap(),
            "Line one\nline two that is folded over two lines"
        );
        assert!(parse("not a calendar").is_none());
    }

    #[test]
    fn expands_events_in_window() {
        let cal = parse(FEED).unwrap();
        let mut occ = occurrences(&cal, utc(2026, 3, 1, 0, 0), utc(2026, 4, 30, 0, 0));
        occ.sort_by_key(|o| o.start);
        let list: Vec<(String, DateTime<Utc>)> =
            occ.iter().map(|o| (o.summary.clone(), o.start)).collect();
        assert_eq!(
            list,
            vec![
                ("Choir".into(), utc(2026, 3, 2, 17, 0)),
                ("Choir".into(), utc(2026, 3, 9, 17, 0)),
                ("Dentist, early".into(), utc(2026, 3, 10, 9, 0)),
                ("Holiday".into(), utc(2026, 3, 20, 0, 0)),
                // Moved by its override; 16 March is excluded.
                ("Choir (moved)".into(), utc(2026, 3, 24, 19, 0)),
                // Summer time starts 29 March: 18:00 Berlin is 16:00 UTC.
                ("Choir".into(), utc(2026, 3, 30, 16, 0)),
                ("Choir".into(), utc(2026, 4, 6, 16, 0)),
            ]
        );
        let holiday = occ.iter().find(|o| o.summary == "Holiday").unwrap();
        assert!(holiday.all_day);
        assert_eq!(holiday.end, utc(2026, 3, 21, 0, 0));
        let choir = occ.iter().find(|o| o.summary == "Choir").unwrap();
        assert_eq!(choir.end - choir.start, Duration::hours(1));
    }

    #[test]
    fn window_filters_single_events() {
        let cal = parse(FEED).unwrap();
        let occ = occurrences(&cal, utc(2026, 5, 1, 0, 0), utc(2026, 6, 1, 0, 0));
        assert!(occ.is_empty());
    }

    #[test]
    fn monthly_rules() {
        let cal = parse(
            "BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:a\nDTSTART:20260130T120000Z\nRRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;UNTIL=20260501T000000Z\nSUMMARY:Last workday\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:b\nDTSTART:20260131T080000Z\nRRULE:FREQ=MONTHLY;INTERVAL=1\nSUMMARY:31st\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:c\nDTSTART;VALUE=DATE:20200229\nRRULE:FREQ=YEARLY\nSUMMARY:Leap\nEND:VEVENT\nEND:VCALENDAR\n",
        )
        .unwrap();
        let occ = occurrences(&cal, utc(2026, 1, 1, 0, 0), utc(2028, 12, 31, 0, 0));
        let days = |name: &str| -> Vec<String> {
            let mut v: Vec<_> = occ
                .iter()
                .filter(|o| o.summary == name)
                .map(|o| o.start.format("%Y-%m-%d").to_string())
                .collect();
            v.sort();
            v
        };
        assert_eq!(
            days("Last workday"),
            ["2026-01-30", "2026-02-27", "2026-03-31", "2026-04-30"]
        );
        // Months without a 31st are skipped.
        assert_eq!(
            &days("31st")[..4],
            ["2026-01-31", "2026-03-31", "2026-05-31", "2026-07-31"]
        );
        assert_eq!(days("Leap"), ["2028-02-29"]);
    }

    #[test]
    fn durations_and_offsets() {
        assert_eq!(parse_duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(parse_duration("P1W"), Some(Duration::days(7)));
        assert_eq!(parse_duration("-P1D"), Some(Duration::days(-1)));
        assert_eq!(parse_offset("-0530"), Some(-(5 * 3600 + 30 * 60)));
    }

    #[test]
    fn byday_ordinals() {
        let r = RRule::parse("FREQ=WEEKLY;BYDAY=1MO,-1FR").unwrap();
        assert_eq!(r.by_day, vec![(1, Weekday::Mon), (-1, Weekday::Fri)]);
    }
}
