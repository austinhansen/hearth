//! The "releases" widget: the latest release of repositories, packages and container images,
//! with what changed and, when an integration runs that software, whether it's up to date.
//!
//! Ported from Homarr's releases widget and its release providers
//! (packages/request-handler/src/release-providers): GitHub, GitLab, Codeberg, npm, Docker Hub,
//! LinuxServer.io, GitHub Container Registry and Quay, all through their public APIs.
//!
//! Homarr edits the repository list in a dedicated form. Hearth's settings hold one line per
//! repository: `provider:identifier` and optional `key=value` settings, e.g.
//! `github:homarr-labs/homarr name=Homarr prefix=v precision=3`. Saved Homarr-style objects
//! (`{ provider, identifier, name, versionFilter, … }`) are read too. Provider tokens aren't
//! stored, so only public projects work (GitHub allows 60 unauthenticated calls an hour,
//! which the six-hour cache keeps well within).

use std::cmp::Ordering;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use futures::future::join_all;
use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::integrations::adapters::util::date;
use crate::integrations::{self, Error, REGISTRY};
use crate::widgets::{Opt, Registry, WidgetCtx, WidgetDef};

pub fn register(r: &mut Registry) {
    r.add(
        WidgetDef::new("releases", "Releases", "upload")
            .describe("The latest releases of repositories and container images, with their changelogs.")
            .integration_categories(&["serviceVersion"])
            .optional_integrations()
            .size(1, 1)
            .refresh(3600)
            .opt(Opt::select("layout", "Layout", "comfortable", &[("comfortable", "Comfortable"), ("compact", "Compact")]).help("Compact shows every repository on one line."))
            .opt(
                Opt::select("summary", "Summary", "count", &[("detailed", "Count and status bar"), ("count", "Count only"), ("hidden", "Hidden")])
                    .help("What to show above the list. The status bar has one segment per repository."),
            )
            .opt(Opt::switch("groupReleases", "Group releases by status", true).help("Turn off for one list without section headings."))
            .opt(
                Opt::multi_select(
                    "sections",
                    "Sections",
                    &["new", "attention", "upToDate", "quiet"],
                    &[("new", "New"), ("attention", "Needs attention"), ("upToDate", "Up to date"), ("quiet", "Quiet")],
                )
                .help("Groups of repositories to show. Hidden groups aren't listed at all."),
            )
            .opt(
                Opt::select(
                    "newReleaseWithin",
                    "Highlight new releases for",
                    "1w",
                    &[("never", "Never"), ("1d", "1 day"), ("3d", "3 days"), ("1w", "1 week"), ("2w", "2 weeks"), ("1M", "1 month"), ("3M", "3 months")],
                )
                .help("Releases published within this period are listed under New until you mark them as viewed."),
            )
            .opt(
                Opt::select(
                    "staleReleaseWithin",
                    "Move to Quiet after",
                    "6M",
                    &[("never", "Never"), ("1M", "1 month"), ("3M", "3 months"), ("6M", "6 months"), ("1y", "1 year"), ("2y", "2 years")],
                )
                .help("Repositories without a release for this long are listed under Quiet."),
            )
            .opt(Opt::switch("showChangelogPreview", "Show a changelog preview", true))
            .opt(repositories_option()),
    );
    r.data.insert("releases", |c| Box::pin(data(c)));
}

fn repositories_option() -> Opt {
    let mut o = Opt::multi_text("repositories", "Repositories").help(
        "One per line: provider:identifier, then optional name=…, prefix=…, precision=…, suffix=…, stable, \
         url=…, icon=… and integration=… (the name of an attached integration running it). Providers: github, \
         gitlab, codeberg, npm, dockerHub, linuxServerIO, ghcr, quay. Example: github:homarr-labs/homarr name=Homarr prefix=v precision=3",
    );
    o.default = json!([
        "github:homarr-labs/homarr name=Homarr prefix=v precision=3 icon=https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/png/homarr.png"
    ]);
    o
}

// --- providers ---------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Github,
    DockerHub,
    Gitlab,
    Npm,
    Codeberg,
    LinuxServerIo,
    Ghcr,
    Quay,
}

impl Provider {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "github" => Provider::Github,
            "dockerhub" | "docker" | "docker.io" => Provider::DockerHub,
            "gitlab" => Provider::Gitlab,
            "npm" => Provider::Npm,
            "codeberg" => Provider::Codeberg,
            "linuxserverio" | "linuxserver" | "lscr" | "lscr.io" => Provider::LinuxServerIo,
            "githubcontainerregistry" | "ghcr" | "ghcr.io" => Provider::Ghcr,
            "quay" | "quay.io" => Provider::Quay,
            _ => return None,
        })
    }
    pub fn key(self) -> &'static str {
        match self {
            Provider::Github => "github",
            Provider::DockerHub => "dockerHub",
            Provider::Gitlab => "gitlab",
            Provider::Npm => "npm",
            Provider::Codeberg => "codeberg",
            Provider::LinuxServerIo => "linuxServerIO",
            Provider::Ghcr => "gitHubContainerRegistry",
            Provider::Quay => "quay",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Provider::Github => "GitHub",
            Provider::DockerHub => "Docker Hub",
            Provider::Gitlab => "GitLab",
            Provider::Npm => "npm",
            Provider::Codeberg => "Codeberg",
            Provider::LinuxServerIo => "LinuxServer.io",
            Provider::Ghcr => "GitHub Container Registry",
            Provider::Quay => "Quay",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Provider::Github | Provider::Ghcr => {
                "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons@master/svg/github.svg"
            }
            Provider::DockerHub => {
                "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons@master/svg/docker.svg"
            }
            Provider::Gitlab => {
                "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons@master/svg/gitlab.svg"
            }
            Provider::Npm => {
                "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons@master/svg/npm.svg"
            }
            Provider::Codeberg => {
                "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons@master/svg/codeberg.svg"
            }
            Provider::LinuxServerIo => {
                "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons@master/svg/linuxserver-io.svg"
            }
            Provider::Quay => {
                "https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons@master/png/quay.png"
            }
        }
    }
    fn default_url(self) -> &'static str {
        match self {
            Provider::Github => "https://api.github.com",
            Provider::DockerHub => "https://hub.docker.com",
            Provider::Gitlab => "https://gitlab.com",
            Provider::Npm => "https://registry.npmjs.org",
            Provider::Codeberg => "https://codeberg.org",
            Provider::LinuxServerIo => "https://api.linuxserver.io",
            Provider::Ghcr => "https://ghcr.io",
            Provider::Quay => "https://quay.io",
        }
    }
    fn registry_prefix(self) -> Option<&'static str> {
        match self {
            Provider::DockerHub => Some("docker.io/"),
            Provider::Ghcr => Some("ghcr.io/"),
            Provider::LinuxServerIo => Some("lscr.io/"),
            Provider::Quay => Some("quay.io/"),
            _ => None,
        }
    }
}

// --- repository settings -----------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Repo {
    pub id: String,
    pub provider: Option<Provider>,
    pub identifier: String,
    pub name: Option<String>,
    pub prefix: String,
    pub precision: Option<usize>,
    pub suffix: String,
    pub exclude_prereleases: bool,
    pub icon_url: Option<String>,
    pub provider_url: Option<String>,
    pub integrations: Vec<String>,
}

/// Split a settings line into words, keeping "quoted values" together.
fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for ch in s.chars() {
        match ch {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn parse_line(line: &str) -> Option<Repo> {
    let mut w = words(line.trim()).into_iter();
    let head = w.next()?;
    let mut repo = Repo::default();
    match head.split_once(':') {
        Some((p, id)) if Provider::parse(p).is_some() => {
            repo.provider = Provider::parse(p);
            repo.identifier = id.trim().to_string();
        }
        _ => repo.identifier = head.clone(),
    }
    for word in w {
        let (k, v) = word
            .split_once('=')
            .map_or((word.as_str(), ""), |(k, v)| (k, v));
        match k.to_ascii_lowercase().as_str() {
            "name" => repo.name = Some(v.to_string()).filter(|s| !s.is_empty()),
            "prefix" => repo.prefix = v.to_string(),
            "suffix" => repo.suffix = v.to_string(),
            "precision" => repo.precision = v.parse().ok().filter(|p| *p <= MAX_PRECISION),
            "stable" | "excludeprereleases" => {
                repo.exclude_prereleases = v.is_empty() || v == "true"
            }
            "url" | "providerurl" => {
                repo.provider_url = Some(v.to_string()).filter(|s| crate::db::is_http(s))
            }
            "icon" | "iconurl" => repo.icon_url = Some(v.to_string()).filter(|s| !s.is_empty()),
            "integration" => repo.integrations.push(v.to_string()),
            _ => {}
        }
    }
    repo.id = format!(
        "{}:{}",
        repo.provider.map_or("none", Provider::key),
        repo.identifier
    );
    (!repo.identifier.is_empty()).then_some(repo)
}

/// The most version parts a filter may ask for: half of Docker's 128-character tag limit, as
/// in Homarr's `releaseVersionFilterSchema`.
const MAX_PRECISION: usize = 64;

/// A saved filter's precision: a whole number from 0 to [`MAX_PRECISION`]. Anything else
/// (missing, fractional, negative, too large) means no filter, as Homarr's
/// `formatVersionFilterRegex` gives none for a filter its schema rejects.
fn saved_precision(v: &Value) -> Option<usize> {
    let p = v.as_f64()?;
    (p.fract() == 0.0 && (0.0..=MAX_PRECISION as f64).contains(&p)).then_some(p as usize)
}

/// A repository as Homarr saves it.
fn parse_object(v: &Value) -> Option<Repo> {
    let identifier = v["identifier"].as_str()?.trim().to_string();
    let provider = v["provider"].as_str().and_then(Provider::parse);
    let f = &v["versionFilter"];
    let id = v["id"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}:{identifier}", provider.map_or("none", Provider::key)));
    Some(Repo {
        id,
        provider,
        name: v["name"]
            .as_str()
            .map(str::to_string)
            .filter(|s| !s.trim().is_empty()),
        prefix: f["prefix"].as_str().unwrap_or("").to_string(),
        precision: if f.is_object() {
            saved_precision(&f["precision"])
        } else {
            None
        },
        suffix: f["suffix"].as_str().unwrap_or("").to_string(),
        exclude_prereleases: v["excludePrereleases"] == true,
        icon_url: v["iconUrl"].as_str().map(str::to_string),
        provider_url: v["providerUrl"]
            .as_str()
            .map(str::to_string)
            .filter(|s| crate::db::is_http(s)),
        integrations: v["integrationIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|i| i.as_str().map(str::to_string))
            .collect(),
        identifier,
    })
}

pub fn parse_repositories(v: &Value) -> Vec<Repo> {
    let mut seen = std::collections::HashSet::new();
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| match r {
            Value::String(s) => parse_line(s),
            Value::Object(_) => parse_object(r),
            _ => None,
        })
        .filter(|r| seen.insert(r.id.clone()))
        .take(100)
        .collect()
}

// --- versions ------------------------------------------------------------------------------------

/// Homarr's version filter: `^prefix[0-9]+(\.[0-9]+){precision-1}suffix$`.
#[derive(Clone, Debug)]
pub struct VersionPattern {
    prefix: String,
    precision: usize,
    suffix: String,
}

impl VersionPattern {
    pub fn test(&self, tag: &str) -> bool {
        let Some(rest) = tag
            .strip_prefix(self.prefix.as_str())
            .and_then(|r| r.strip_suffix(self.suffix.as_str()))
        else {
            return false;
        };
        if tag.len() < self.prefix.len() + self.suffix.len() {
            return false;
        }
        if self.precision == 0 {
            return rest.is_empty();
        }
        let parts: Vec<&str> = rest.split('.').collect();
        parts.len() == self.precision
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    }
    pub fn source(&self) -> String {
        let digits = vec!["[0-9]+"; self.precision].join("\\.");
        format!(
            "^{}{digits}{}$",
            escape_regex(&self.prefix),
            escape_regex(&self.suffix)
        )
    }
}

/// Homarr's `escapeForRegEx`, for showing the filter as the regex it stands for.
fn escape_regex(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if ".*+?^${}()|[]\\".contains(ch) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn digits_runs(tag: &str) -> Vec<i64> {
    let mut out = Vec::new();
    let mut cur: Option<i64> = None;
    for b in tag.bytes() {
        if b.is_ascii_digit() {
            cur = Some(
                cur.unwrap_or(0)
                    .saturating_mul(10)
                    .saturating_add(i64::from(b - b'0')),
            );
        } else if let Some(n) = cur.take() {
            out.push(n);
        }
    }
    out.extend(cur);
    out
}

fn compare_parts(l: &[i64], r: &[i64]) -> Ordering {
    for i in 0..l.len().max(r.len()) {
        let d = l
            .get(i)
            .copied()
            .unwrap_or(-1)
            .cmp(&r.get(i).copied().unwrap_or(-1));
        if d != Ordering::Equal {
            return d;
        }
    }
    Ordering::Equal
}

/// Sorts the highest version first.
pub fn by_highest_version(l: &str, r: &str) -> Ordering {
    compare_parts(&digits_runs(r), &digits_runs(l))
}

fn all_digits(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

/// `^v?\d{1,4}(\.\d+)*$`
pub fn is_plain_version_tag(tag: &str) -> bool {
    let t = tag.strip_prefix('v').unwrap_or(tag);
    let mut parts = t.split('.');
    parts.next().is_some_and(|first| all_digits(first, 1, 4))
        && parts.all(|p| all_digits(p, 1, usize::MAX))
}

/// `^v?\d+\.\d+`
pub fn is_version_prefixed_tag(tag: &str) -> bool {
    let t = tag.strip_prefix('v').unwrap_or(tag);
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0
        && t[digits..].starts_with('.')
        && t[digits + 1..]
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_digit())
}

/// `^v?\d{1,4}$` or contains `\d\.\d`.
pub fn is_version_like_tag(tag: &str) -> bool {
    let t = tag.strip_prefix('v').unwrap_or(tag);
    if all_digits(t, 1, 4) {
        return true;
    }
    let b = tag.as_bytes();
    b.windows(3)
        .any(|w| w[0].is_ascii_digit() && w[1] == b'.' && w[2].is_ascii_digit())
}

fn by_most_specific_version(l: &str, r: &str) -> Ordering {
    (is_plain_version_tag(r) as i32 - is_plain_version_tag(l) as i32)
        .cmp(&0)
        .then_with(|| digits_runs(r).len().cmp(&digits_runs(l).len()))
        .then_with(|| l.len().cmp(&r.len()))
}

const FLOATING_TAGS: &[&str] = &["latest", "release", "stable"];

// --- results and errors ----------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub latest_release: String,
    pub latest_release_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_from_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_pre_release: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_fork: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_archived: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stars_count: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_issues: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forks_count: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LookupError {
    pub code: &'static str,
    pub message: String,
}

fn lookup_err(code: &'static str, message: impl Into<String>) -> LookupError {
    LookupError {
        code,
        message: message.into(),
    }
}

fn no_releases(identifier: &str) -> LookupError {
    lookup_err(
        "noReleasesFound",
        format!("{identifier} has no published releases"),
    )
}

fn no_matching_version(tags: &[String], pattern: Option<&VersionPattern>) -> LookupError {
    let sample = format!(
        "Sample tags: [{}]",
        tags.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
    );
    match pattern {
        Some(p) => lookup_err(
            "noMatchingVersion",
            format!(
                "Regex /{}/ matched 0/{} tags. {sample}",
                p.source(),
                tags.len()
            ),
        ),
        None => lookup_err(
            "noMatchingVersion",
            format!("None of the {} tags is a version. {sample}", tags.len()),
        ),
    }
}

type LR<T> = Result<T, LookupError>;

/// Homarr's selectNewestRelease: newest by date among those passing the filters.
pub fn select_newest_release(
    releases: Vec<Release>,
    pattern: Option<&VersionPattern>,
    exclude_pre: bool,
) -> LR<Release> {
    let tags: Vec<String> = releases.iter().map(|r| r.latest_release.clone()).collect();
    releases
        .into_iter()
        .filter(|r| !exclude_pre || r.is_pre_release != Some(true))
        .filter(|r| pattern.is_none_or(|p| p.test(&r.latest_release)))
        .max_by(|a, b| {
            a.latest_release_at
                .cmp(&b.latest_release_at)
                .then(Ordering::Greater)
        })
        .ok_or_else(|| {
            if exclude_pre {
                lookup_err(
                    "noMatchingVersion",
                    "No stable release matches the configured version filter",
                )
            } else {
                no_matching_version(&tags, pattern)
            }
        })
}

// --- registry tags -----------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct RegistryTag {
    pub name: String,
    pub date: Option<DateTime<Utc>>,
    pub digest: Option<String>,
}

fn tag_time(t: &RegistryTag) -> i64 {
    t.date.map_or(0, |d| d.timestamp_millis())
}

fn pick_highest_version_tag<'a>(
    tags: impl Iterator<Item = &'a RegistryTag>,
) -> Option<&'a RegistryTag> {
    let mut v: Vec<&RegistryTag> = tags.collect();
    v.sort_by(|l, r| {
        by_highest_version(&l.name, &r.name).then_with(|| tag_time(r).cmp(&tag_time(l)))
    });
    v.into_iter().next()
}

fn pick_most_specific_version_tag<'a>(
    tags: impl Iterator<Item = &'a RegistryTag>,
) -> Option<&'a RegistryTag> {
    let mut v: Vec<&RegistryTag> = tags.filter(|t| is_version_like_tag(&t.name)).collect();
    v.sort_by(|l, r| by_most_specific_version(&l.name, &r.name));
    v.into_iter().next()
}

fn find_floating_tag(tags: &[RegistryTag]) -> Option<&RegistryTag> {
    FLOATING_TAGS
        .iter()
        .find_map(|n| tags.iter().find(|t| t.name == *n))
}

fn find_digest_sibling<'a>(
    floating: &RegistryTag,
    tags: &'a [RegistryTag],
) -> Option<&'a RegistryTag> {
    let digest = floating.digest.as_ref()?;
    pick_most_specific_version_tag(
        tags.iter()
            .filter(|t| t.name != floating.name && t.digest.as_ref() == Some(digest)),
    )
}

fn has_unresolved_floating_tag(tags: &[RegistryTag], floating: Option<&RegistryTag>) -> bool {
    let Some(floating) = floating.or_else(|| find_floating_tag(tags)) else {
        return false;
    };
    find_digest_sibling(floating, tags).is_none_or(|v| !is_version_prefixed_tag(&v.name))
}

fn release_from_tag(t: &RegistryTag) -> Release {
    Release {
        latest_release: t.name.clone(),
        latest_release_at: t.date,
        ..Default::default()
    }
}

/// Homarr's selectRegistryRelease for Docker Hub and Quay tag lists.
pub fn select_registry_release(
    tags: &[RegistryTag],
    identifier: &str,
    pattern: Option<&VersionPattern>,
    tag: Option<&str>,
) -> LR<Release> {
    let newest = tags
        .iter()
        .max_by_key(|t| tag_time(t))
        .ok_or_else(|| no_releases(identifier))?;
    if let Some(p) = pattern {
        let names: Vec<String> = tags.iter().map(|t| t.name.clone()).collect();
        return pick_highest_version_tag(tags.iter().filter(|t| p.test(&t.name)))
            .map(release_from_tag)
            .ok_or_else(|| no_matching_version(&names, Some(p)));
    }
    if let Some(tag) = tag {
        let selected = tags
            .iter()
            .find(|t| t.name == tag)
            .ok_or_else(|| lookup_err("noMatchingVersion", format!("No tag named {tag}")))?;
        if let Some(v) = find_digest_sibling(selected, tags) {
            return Ok(Release {
                latest_release: v.name.clone(),
                latest_release_at: selected.date,
                resolved_from_tag: Some(selected.name.clone()),
                ..Default::default()
            });
        }
        return Ok(release_from_tag(selected));
    }
    if let Some(floating) = find_floating_tag(tags) {
        if let Some(v) = find_digest_sibling(floating, tags) {
            return Ok(Release {
                latest_release: v.name.clone(),
                latest_release_at: floating.date,
                resolved_from_tag: Some(floating.name.clone()),
                ..Default::default()
            });
        }
        let not_older =
            pick_highest_version_tag(tags.iter().filter(|t| is_plain_version_tag(&t.name)))
                .filter(|v| tag_time(v) >= tag_time(floating));
        return Ok(release_from_tag(not_older.unwrap_or(floating)));
    }
    Ok(release_from_tag(
        pick_highest_version_tag(tags.iter().filter(|t| is_plain_version_tag(&t.name)))
            .unwrap_or(newest),
    ))
}

// --- HTTP -----------------------------------------------------------------------------------------------

/// encodeURIComponent.
pub fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn owned_name(identifier: &str, format: &str) -> LR<(String, String)> {
    let parts: Vec<&str> = identifier.split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [owner, name, ..] => Ok((owner.to_string(), name.to_string())),
        _ => Err(lookup_err(
            "invalidIdentifier",
            format!("Cannot parse \"{identifier}\" as {format}"),
        )),
    }
}

fn github_repo_from_url(url: Option<&str>) -> Option<String> {
    let url = reqwest::Url::parse(url?).ok()?;
    if url.host_str() != Some("github.com") {
        return None;
    }
    let parts: Vec<&str> = url.path().split('/').filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [owner, repo, ..] => Some(format!("{owner}/{}", repo.trim_end_matches(".git"))),
        _ => None,
    }
}

struct Http {
    client: reqwest::Client,
}

impl Http {
    async fn send(
        &self,
        method: reqwest::Method,
        url: &str,
        headers: HeaderMap,
    ) -> LR<reqwest::Response> {
        let res = self
            .client
            .request(method, url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| lookup_err("unexpected", Error::from(e).to_string()))?;
        let s = res.status();
        if s.is_success() {
            return Ok(res);
        }
        let limited = s.as_u16() == 429
            || (s.as_u16() == 403
                && res
                    .headers()
                    .get("x-ratelimit-remaining")
                    .is_some_and(|v| v == "0"));
        let code = match s.as_u16() {
            _ if limited => "rateLimited",
            401 | 403 | 404 => "notFound",
            _ => "unexpected",
        };
        Err(lookup_err(
            code,
            format!(
                "{} responded {}",
                url.split('?').next().unwrap_or(url),
                s.as_u16()
            ),
        ))
    }
    async fn json(&self, url: &str, headers: HeaderMap) -> LR<Value> {
        let res = self.send(reqwest::Method::GET, url, headers).await?;
        res.json()
            .await
            .map_err(|e| lookup_err("unexpected", format!("{url}: {e}")))
    }
    async fn get(&self, url: &str) -> LR<Value> {
        self.json(url, HeaderMap::new()).await
    }
}

/// Optional project details, cached for a day; failures leave them out.
async fn details_cached<F>(key: String, f: F) -> Details
where
    F: Future<Output = LR<Details>>,
{
    integrations::cached(
        format!("releases:details:{key}"),
        Duration::from_secs(86_400),
        async move { f.await.map_err(|e| Error::Other(e.message)) },
    )
    .await
    .unwrap_or_default()
}

pub struct Lookup {
    pub base_url: String,
    pub identifier: String,
    pub tag: Option<String>,
    pub pattern: Option<VersionPattern>,
    pub exclude_prereleases: bool,
}

/// Split `image:tag` for registries (and drop a registry host prefix).
pub fn split_reference(p: Provider, identifier: &str) -> (String, Option<String>) {
    let t = identifier.trim();
    let Some(prefix) = p.registry_prefix() else {
        return (t.to_string(), None);
    };
    let without = t.strip_prefix(prefix).unwrap_or(t);
    let without = without.split('@').next().unwrap_or(without);
    let after_slash = without.rfind('/').map_or(0, |i| i + 1);
    match without[after_slash..].find(':') {
        Some(i) => {
            let at = after_slash + i;
            let tag = &without[at + 1..];
            (
                without[..at].to_string(),
                (!tag.is_empty()).then(|| tag.to_string()),
            )
        }
        None => (without.to_string(), None),
    }
}

pub fn create_lookup(repo: &Repo, p: Provider) -> LR<Lookup> {
    let (identifier, tag) = split_reference(p, &repo.identifier);
    if identifier.is_empty() {
        return Err(lookup_err("invalidIdentifier", "The identifier is empty"));
    }
    if p == Provider::LinuxServerIo
        && tag
            .as_deref()
            .is_some_and(|t| t != "latest" && !is_version_like_tag(t))
    {
        return Err(lookup_err(
            "invalidIdentifier",
            "LinuxServer.io does not support explicit tracks. Use Docker Hub or GHCR for tagged images.",
        ));
    }
    Ok(Lookup {
        base_url: repo
            .provider_url
            .clone()
            .unwrap_or_else(|| p.default_url().to_string())
            .trim_end_matches('/')
            .to_string(),
        identifier,
        tag: tag.filter(|t| !is_version_like_tag(t)),
        pattern: repo.precision.map(|precision| VersionPattern {
            prefix: repo.prefix.clone(),
            precision,
            suffix: repo.suffix.clone(),
        }),
        exclude_prereleases: repo.exclude_prereleases,
    })
}

// GitHub ---------------------------------------------------------------------------------------------

fn github_headers() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(ACCEPT, "application/vnd.github+json".parse().unwrap());
    h
}

pub fn github_releases(list: &[Value]) -> Vec<Release> {
    list.iter()
        .filter(|r| r["draft"] != true)
        .filter_map(|r| {
            Some(Release {
                latest_release: r["tag_name"].as_str()?.to_string(),
                latest_release_at: Some(date(&r["published_at"])?),
                release_url: r["html_url"].as_str().map(str::to_string),
                release_description: r["body"].as_str().map(str::to_string),
                is_pre_release: r["prerelease"].as_bool(),
                ..Default::default()
            })
        })
        .collect()
}

async fn github(http: &Http, l: &Lookup) -> LR<(Release, Details)> {
    let (owner, name) = owned_name(&l.identifier, "owner/repository")?;
    let per_page = if l.pattern.is_some() { 100 } else { 10 };
    let mut all = Vec::new();
    for page in 1..=20 {
        let url = format!(
            "{}/repos/{}/{}/releases?per_page={per_page}&page={page}",
            l.base_url,
            enc(&owner),
            enc(&name)
        );
        let v = match http.json(&url, github_headers()).await {
            Ok(v) => v,
            // GitHub serves only the first 1000 releases; use what came before.
            Err(e) if e.message.ends_with("422") && !all.is_empty() => break,
            Err(e) => return Err(e),
        };
        let list = v.as_array().cloned().unwrap_or_default();
        let found = github_releases(&list).iter().any(|r| {
            (!l.exclude_prereleases || r.is_pre_release != Some(true))
                && l.pattern.as_ref().is_none_or(|p| p.test(&r.latest_release))
        });
        let short = list.len() < per_page;
        all.extend(list);
        if found || short {
            break;
        }
    }
    if all.is_empty() {
        return Err(no_releases(&l.identifier));
    }
    let release = select_newest_release(
        github_releases(&all),
        l.pattern.as_ref(),
        l.exclude_prereleases,
    )?;
    let url = format!("{}/repos/{}/{}", l.base_url, enc(&owner), enc(&name));
    let details = details_cached(format!("{}:{}", l.base_url, l.identifier), async {
        let d = http.json(&url, github_headers()).await?;
        Ok(Details {
            project_url: d["html_url"].as_str().map(str::to_string),
            project_description: d["description"].as_str().map(str::to_string),
            is_fork: d["fork"].as_bool(),
            is_archived: d["archived"].as_bool(),
            created_at: date(&d["created_at"]),
            stars_count: d["stargazers_count"].as_f64(),
            open_issues: d["open_issues_count"].as_f64(),
            forks_count: d["forks_count"].as_f64(),
        })
    })
    .await;
    Ok((release, details))
}

// GitLab ---------------------------------------------------------------------------------------------

pub fn gitlab_releases(list: &[Value], now: DateTime<Utc>) -> Vec<Release> {
    list.iter()
        .filter_map(|r| {
            let at = date(&r["released_at"])?;
            Some(Release {
                latest_release: r["tag_name"].as_str()?.to_string(),
                latest_release_at: Some(at),
                release_url: r["_links"]["self"].as_str().map(str::to_string),
                release_description: r["description"].as_str().map(str::to_string),
                // GitLab marks upcoming releases by a future date.
                is_pre_release: Some(at > now),
                ..Default::default()
            })
        })
        .collect()
}

async fn gitlab(http: &Http, l: &Lookup) -> LR<(Release, Details)> {
    let project = format!("{}/api/v4/projects/{}", l.base_url, enc(&l.identifier));
    let v = http
        .get(&format!("{project}/releases?per_page=100"))
        .await?;
    let list = v.as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        return Err(no_releases(&l.identifier));
    }
    // Homarr doesn't apply "exclude pre-releases" to GitLab.
    let release = select_newest_release(
        gitlab_releases(&list, Utc::now()),
        l.pattern.as_ref(),
        false,
    )?;
    let details = details_cached(format!("{}:{}", l.base_url, l.identifier), async {
        let p = http.get(&project).await?;
        Ok(Details {
            project_url: p["web_url"].as_str().map(str::to_string),
            project_description: p["description"].as_str().map(str::to_string),
            is_fork: Some(!p["forked_from_project"].is_null()),
            is_archived: p["archived"].as_bool(),
            created_at: date(&p["created_at"]),
            stars_count: p["star_count"].as_f64(),
            open_issues: p["open_issues_count"].as_f64(),
            forks_count: p["forks_count"].as_f64(),
        })
    })
    .await;
    Ok((release, details))
}

// Codeberg (Forgejo) ---------------------------------------------------------------------------------

pub fn codeberg_releases(list: &[Value]) -> Vec<Release> {
    list.iter()
        .filter_map(|r| {
            Some(Release {
                latest_release: r["tag_name"].as_str()?.to_string(),
                latest_release_at: Some(date(&r["published_at"])?),
                release_url: r["html_url"]
                    .as_str()
                    .or_else(|| r["url"].as_str())
                    .map(str::to_string),
                release_description: r["body"].as_str().map(str::to_string),
                is_pre_release: r["prerelease"].as_bool(),
                ..Default::default()
            })
        })
        .collect()
}

async fn codeberg(http: &Http, l: &Lookup) -> LR<(Release, Details)> {
    let (owner, name) = owned_name(&l.identifier, "owner/repository")?;
    let repo_url = format!("{}/api/v1/repos/{}/{}", l.base_url, enc(&owner), enc(&name));
    let mut releases_url = format!("{repo_url}/releases");
    if l.exclude_prereleases {
        releases_url.push_str("?pre-release=false&draft=false");
    }
    let list = match http.get(&releases_url).await {
        Ok(v) => v.as_array().cloned().unwrap_or_default(),
        Err(e) if e.code == "notFound" => {
            // Tell a missing repository from one without releases.
            http.get(&repo_url).await?;
            return Err(no_releases(&l.identifier));
        }
        Err(e) => return Err(e),
    };
    if list.is_empty() && !l.exclude_prereleases {
        return Err(no_releases(&l.identifier));
    }
    let release = select_newest_release(
        codeberg_releases(&list),
        l.pattern.as_ref(),
        l.exclude_prereleases,
    )?;
    let details = details_cached(format!("{}:{}", l.base_url, l.identifier), async {
        let r = http.get(&repo_url).await?;
        Ok(Details {
            project_url: r["html_url"].as_str().map(str::to_string),
            project_description: r["description"].as_str().map(str::to_string),
            is_fork: r["fork"].as_bool(),
            is_archived: r["archived"].as_bool(),
            created_at: date(&r["created_at"]),
            stars_count: r["stars_count"].as_f64(),
            open_issues: r["open_issues_count"].as_f64(),
            forks_count: r["forks_count"].as_f64(),
        })
    })
    .await;
    Ok((release, details))
}

// npm ------------------------------------------------------------------------------------------------

pub fn npm_release(pkg: &Value, identifier: &str, pattern: Option<&VersionPattern>) -> LR<Release> {
    let name = pkg["name"].as_str().unwrap_or(identifier);
    let times: Vec<(String, DateTime<Utc>)> = pkg["time"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| k.as_str() != "created" && k.as_str() != "modified")
        .filter_map(|(k, v)| Some((k.clone(), date(v)?)))
        .collect();
    if times.is_empty() {
        return Err(no_releases(identifier));
    }
    let latest = pkg["dist-tags"]["latest"].as_str();
    let candidates = times
        .into_iter()
        .filter(|(v, _)| pattern.is_some() || latest.is_none_or(|l| l == v));
    let releases = candidates
        .map(|(version, at)| Release {
            release_url: Some(format!(
                "https://www.npmjs.com/package/{}/v/{}",
                enc(name),
                enc(&version)
            )),
            release_description: Some(
                pkg["versions"][&version]["description"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
            ),
            latest_release: version,
            latest_release_at: Some(at),
            ..Default::default()
        })
        .collect();
    select_newest_release(releases, pattern, false)
}

async fn npm(http: &Http, l: &Lookup) -> LR<(Release, Details)> {
    let pkg = http
        .get(&format!("{}/{}", l.base_url, enc(&l.identifier)))
        .await?;
    Ok((
        npm_release(&pkg, &l.identifier, l.pattern.as_ref())?,
        Details::default(),
    ))
}

// Docker Hub -----------------------------------------------------------------------------------------

fn docker_tags(list: &[Value]) -> Vec<RegistryTag> {
    list.iter()
        .filter_map(|t| {
            Some(RegistryTag {
                name: t["name"].as_str()?.to_string(),
                date: Some(date(&t["last_updated"])?),
                digest: t["digest"].as_str().map(str::to_string),
            })
        })
        .collect()
}

async fn docker_hub(http: &Http, l: &Lookup) -> LR<(Release, Details)> {
    let (owner, name) = if l.identifier.contains('/') {
        owned_name(&l.identifier, "namespace/repository")?
    } else {
        ("library".into(), l.identifier.clone())
    };
    let repo_url = format!(
        "{}/v2/namespaces/{}/repositories/{}",
        l.base_url,
        enc(&owner),
        enc(&name)
    );
    let mut tags: Vec<RegistryTag> = Vec::new();
    let mut selected: Option<RegistryTag> = None;
    if let (Some(tag), None) = (&l.tag, &l.pattern) {
        let t = http
            .get(&format!("{repo_url}/tags/{}", enc(tag)))
            .await
            .map_err(|e| {
                if e.code == "notFound" {
                    lookup_err("noMatchingVersion", format!("No tag named {tag}"))
                } else {
                    e
                }
            })?;
        tags.extend(docker_tags(&[t]));
        selected = tags.first().cloned();
    }
    if selected.as_ref().is_none_or(|s| s.digest.is_some()) {
        for page in 1..=5 {
            let res = http
                .get(&format!("{repo_url}/tags?page_size=100&page={page}"))
                .await;
            let v = match res {
                Ok(v) => v,
                // With the requested tag in hand, more versions are a bonus.
                Err(_) if selected.is_some() => break,
                Err(e) => return Err(e),
            };
            tags.extend(docker_tags(
                v["results"].as_array().map_or(&[][..], Vec::as_slice),
            ));
            let more = match (&l.pattern, &selected) {
                (Some(p), _) => !tags.iter().any(|t| p.test(&t.name)),
                (None, Some(s)) => has_unresolved_floating_tag(&tags, Some(s)),
                (None, None) => page < 2 && has_unresolved_floating_tag(&tags, None),
            };
            if v["next"].as_str().is_none_or(str::is_empty) || !more {
                break;
            }
        }
    }
    let release =
        select_registry_release(&tags, &l.identifier, l.pattern.as_ref(), l.tag.as_deref())?;
    let details = details_cached(format!("{}:{}", l.base_url, l.identifier), async {
        let r = http.get(&format!("{repo_url}/")).await?;
        let ns = r["namespace"].as_str().unwrap_or(&owner);
        let n = r["name"].as_str().unwrap_or(&name);
        let page = if ns == "library" {
            format!("_/{n}")
        } else {
            format!("r/{ns}/{n}")
        };
        Ok(Details {
            project_url: Some(format!("https://hub.docker.com/{page}")),
            project_description: r["description"].as_str().map(str::to_string),
            created_at: date(&r["date_registered"]),
            stars_count: r["star_count"].as_f64(),
            ..Default::default()
        })
    })
    .await;
    Ok((release, details))
}

// Quay -----------------------------------------------------------------------------------------------

/// Quay dates tags like an e-mail: "Thu, 19 Nov 2026 18:01:52 -0000".
pub fn quay_tags(repo: &Value) -> Vec<RegistryTag> {
    repo["tags"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, t)| {
            let at = t["last_modified"]
                .as_str()
                .and_then(|s| DateTime::parse_from_rfc2822(s).ok().map(|d| d.to_utc()))
                .or_else(|| date(&t["last_modified"]))?;
            Some(RegistryTag {
                name: t["name"].as_str()?.to_string(),
                date: Some(at),
                digest: t["manifest_digest"].as_str().map(str::to_string),
            })
        })
        .collect()
}

async fn quay(http: &Http, l: &Lookup) -> LR<(Release, Details)> {
    let (ns, name) = owned_name(&l.identifier, "namespace/repository")?;
    let path = format!("{}/{}", enc(&ns), enc(&name));
    let repo = http
        .get(&format!(
            "{}/api/v1/repository/{path}?includeTags=true",
            l.base_url
        ))
        .await?;
    let mut release = select_registry_release(
        &quay_tags(&repo),
        &l.identifier,
        l.pattern.as_ref(),
        l.tag.as_deref(),
    )?;
    let project_url = format!("https://quay.io/repository/{path}");
    release.release_url = Some(format!(
        "{project_url}/tag/{}",
        enc(&release.latest_release)
    ));
    Ok((
        release,
        Details {
            project_url: Some(project_url),
            project_description: repo["description"].as_str().map(str::to_string),
            ..Default::default()
        },
    ))
}

// LinuxServer.io -------------------------------------------------------------------------------------

async fn linuxserver(http: &Http, l: &Lookup) -> LR<(Release, Details)> {
    let parts: Vec<&str> = l.identifier.split('/').filter(|p| !p.is_empty()).collect();
    let name = match parts.as_slice() {
        [_, name, ..] => name.to_string(),
        _ => {
            return Err(lookup_err(
                "invalidIdentifier",
                format!("Cannot parse \"{}\" as linuxserver/image", l.identifier),
            ));
        }
    };
    let v = http.get(&format!("{}/api/v1/images", l.base_url)).await?;
    let image = v["data"]["repositories"]["linuxserver"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|i| i["name"] == name.as_str())
        .ok_or_else(|| {
            lookup_err(
                "notFound",
                format!("Image \"{name}\" is not in the LinuxServer.io registry"),
            )
        })?;
    let details = Details {
        project_url: image["github_url"].as_str().map(str::to_string),
        project_description: image["description"].as_str().map(str::to_string),
        is_archived: image["deprecated"].as_bool(),
        stars_count: image["stars"].as_f64(),
        created_at: date(&image["initial_date"]),
        ..Default::default()
    };
    let version = image["version"]
        .as_str()
        .ok_or_else(|| lookup_err("unexpected", "LinuxServer.io sent no version"))?;
    if let Some(p) = l.pattern.as_ref().filter(|p| !p.test(version)) {
        // The current version doesn't match: look through the project's GitHub history.
        let repo = github_repo_from_url(image["github_url"].as_str())
            .ok_or_else(|| no_matching_version(&[version.to_string()], Some(p)))?;
        let gl = Lookup {
            base_url: Provider::Github.default_url().into(),
            identifier: repo,
            tag: None,
            pattern: Some(p.clone()),
            exclude_prereleases: false,
        };
        let (release, gh) = Box::pin(github(http, &gl)).await?;
        return Ok((
            release,
            Details {
                created_at: details.created_at.or(gh.created_at),
                ..details
            },
        ));
    }
    let release = Release {
        latest_release: version.to_string(),
        latest_release_at: date(&image["version_timestamp"]),
        release_description: image["changelog"][0]["desc"].as_str().map(str::to_string),
        ..Default::default()
    };
    Ok((release, details))
}

// GitHub Container Registry (OCI) --------------------------------------------------------------------

const MANIFEST_ACCEPT: &str = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, \
     application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";

struct Oci<'a> {
    http: &'a Http,
    origin: String,
    repository: String,
    token: String,
    tags: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
struct OciImage {
    tag: String,
    digest: Option<String>,
    created_at: Option<DateTime<Utc>>,
    labels: serde_json::Map<String, Value>,
}

fn next_tags_path(link: Option<&str>) -> Option<String> {
    let link = link?;
    let start = link.find('<')? + 1;
    let end = link[start..].find('>')? + start;
    if !link[end..].contains("rel=\"next\"") {
        return None;
    }
    let url = &link[start..end];
    url.find("tags/list").map(|i| url[i..].to_string())
}

impl<'a> Oci<'a> {
    async fn connect(http: &'a Http, base: &str, repository: String) -> LR<Oci<'a>> {
        let url = reqwest::Url::parse(base)
            .map_err(|_| lookup_err("invalidIdentifier", "The provider address isn't valid"))?;
        let origin = url.origin().ascii_serialization();
        let host = url.host_str().unwrap_or("");
        let scope = enc(&format!("repository:{repository}:pull"));
        let t = http
            .get(&format!("{origin}/token?service={host}&scope={scope}"))
            .await?;
        let token = t["token"]
            .as_str()
            .ok_or_else(|| lookup_err("unexpected", "The registry sent no token"))?
            .to_string();
        Ok(Oci {
            http,
            origin,
            repository,
            token,
            tags: None,
        })
    }

    fn headers(&self, manifest: bool) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert(
            AUTHORIZATION,
            format!("Bearer {}", self.token).parse().unwrap(),
        );
        if manifest {
            h.insert(ACCEPT, MANIFEST_ACCEPT.parse().unwrap());
        }
        h
    }

    fn url(&self, path: &str) -> String {
        format!("{}/v2/{}/{path}", self.origin, self.repository)
    }

    async fn list_tags(&mut self) -> LR<Vec<String>> {
        if let Some(t) = &self.tags {
            return Ok(t.clone());
        }
        let mut tags = Vec::new();
        let mut path = Some("tags/list?n=1000".to_string());
        for _ in 0..5 {
            let Some(p) = path.take() else { break };
            let res = self
                .http
                .send(reqwest::Method::GET, &self.url(&p), self.headers(false))
                .await?;
            path = next_tags_path(res.headers().get("link").and_then(|v| v.to_str().ok()));
            let v: Value = res
                .json()
                .await
                .map_err(|e| lookup_err("unexpected", e.to_string()))?;
            tags.extend(
                v["tags"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|t| t.as_str().map(str::to_string)),
            );
        }
        self.tags = Some(tags.clone());
        Ok(tags)
    }

    async fn manifest(&self, reference: &str) -> LR<(Value, Option<String>)> {
        let res = self
            .http
            .send(
                reqwest::Method::GET,
                &self.url(&format!("manifests/{reference}")),
                self.headers(true),
            )
            .await?;
        let digest = res
            .headers()
            .get("docker-content-digest")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let v: Value = res
            .json()
            .await
            .map_err(|e| lookup_err("unexpected", e.to_string()))?;
        Ok((v, digest))
    }

    async fn image(&self, tag: &str) -> LR<OciImage> {
        let (mut manifest, digest) = self.manifest(tag).await?;
        if manifest["config"].is_null()
            && let Some(platform) = manifest["manifests"][0]["digest"].as_str()
        {
            manifest = self.manifest(platform).await?.0;
        }
        let config_digest = manifest["config"]["digest"].as_str().ok_or_else(|| {
            lookup_err(
                "unexpected",
                format!("Image manifest of {}:{tag} has no config", self.repository),
            )
        })?;
        let config = self
            .http
            .json(
                &self.url(&format!("blobs/{config_digest}")),
                self.headers(false),
            )
            .await?;
        Ok(OciImage {
            tag: tag.to_string(),
            digest,
            created_at: date(&config["created"]),
            labels: config["config"]["Labels"]
                .as_object()
                .cloned()
                .unwrap_or_default(),
        })
    }

    async fn floating_image(&self) -> LR<Option<OciImage>> {
        for tag in FLOATING_TAGS {
            match self.image(tag).await {
                Ok(i) => return Ok(Some(i)),
                Err(e) if e.code == "notFound" => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    async fn tag_with_digest(&self, candidates: &[String], digest: &str) -> LR<Option<String>> {
        for c in candidates {
            match self
                .http
                .send(
                    reqwest::Method::HEAD,
                    &self.url(&format!("manifests/{c}")),
                    self.headers(true),
                )
                .await
            {
                Ok(res)
                    if res
                        .headers()
                        .get("docker-content-digest")
                        .is_some_and(|d| d == digest) =>
                {
                    return Ok(Some(c.clone()));
                }
                Ok(_) => {}
                Err(e) if e.code == "notFound" => {}
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }
}

const LABEL_VERSION: &str = "org.opencontainers.image.version";

fn is_build_label(l: &str) -> bool {
    !is_version_like_tag(l) && l.bytes().any(|b| b.is_ascii_digit())
}

fn to_candidates(tags: &[String]) -> Vec<RegistryTag> {
    tags.iter()
        .rev()
        .map(|n| RegistryTag {
            name: n.clone(),
            date: None,
            digest: None,
        })
        .collect()
}

async fn label_version(
    oci: &Oci<'_>,
    image: &OciImage,
    digest: &str,
    usable: fn(&str) -> bool,
) -> LR<Option<String>> {
    let Some(label) = image.labels.get(LABEL_VERSION).and_then(Value::as_str) else {
        return Ok(None);
    };
    if label == image.tag || !usable(label) {
        return Ok(None);
    }
    let mut candidates = vec![label.to_string()];
    candidates.extend(FLOATING_TAGS.iter().map(|t| format!("{t}-{label}")));
    Ok(oci
        .tag_with_digest(&candidates, digest)
        .await?
        .map(|_| label.to_string()))
}

async fn floating_version(oci: &mut Oci<'_>, image: &OciImage) -> LR<Option<String>> {
    let Some(digest) = image.digest.clone() else {
        return Ok(None);
    };
    if let Some(v) = label_version(oci, image, &digest, is_version_like_tag).await? {
        return Ok(Some(v));
    }
    let mut versions: Vec<String> = oci
        .list_tags()
        .await?
        .into_iter()
        .filter(|t| is_plain_version_tag(t))
        .collect();
    versions.sort_by(|l, r| by_highest_version(l, r));
    versions.truncate(5);
    if let Some(t) = oci.tag_with_digest(&versions, &digest).await? {
        return Ok(Some(t));
    }
    label_version(oci, image, &digest, is_build_label).await
}

async fn tagged_image(
    oci: &mut Oci<'_>,
    identifier: &str,
    pattern: Option<&VersionPattern>,
) -> LR<OciImage> {
    let tags = oci.list_tags().await?;
    if tags.is_empty() {
        return Err(no_releases(identifier));
    }
    let candidates = to_candidates(&tags);
    if let Some(p) = pattern {
        let tag = pick_highest_version_tag(candidates.iter().filter(|t| p.test(&t.name)))
            .ok_or_else(|| no_matching_version(&tags, Some(p)))?;
        return oci.image(&tag.name).await;
    }
    let tiers: [fn(&str) -> bool; 3] = [
        is_plain_version_tag,
        is_version_prefixed_tag,
        is_version_like_tag,
    ];
    if let Some(tag) = tiers
        .iter()
        .find_map(|tier| pick_highest_version_tag(candidates.iter().filter(|t| tier(&t.name))))
    {
        return oci.image(&tag.name).await;
    }
    let mut newest: Option<OciImage> = None;
    for t in tags.iter().rev().take(5) {
        let i = oci.image(t).await?;
        if newest.as_ref().is_none_or(|n| i.created_at > n.created_at) {
            newest = Some(i);
        }
    }
    newest.ok_or_else(|| no_releases(identifier))
}

async fn ghcr(http: &Http, l: &Lookup) -> LR<(Release, Details)> {
    let parts: Vec<&str> = l.identifier.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 2 {
        return Err(lookup_err(
            "invalidIdentifier",
            format!("Cannot parse \"{}\" as owner/package", l.identifier),
        ));
    }
    let (owner, package) = (parts[0].to_string(), parts[1..].join("/"));
    let mut oci = Oci::connect(http, &l.base_url, format!("{owner}/{package}")).await?;
    let (image, version) = if l.pattern.is_some() {
        (
            tagged_image(&mut oci, &l.identifier, l.pattern.as_ref()).await?,
            None,
        )
    } else if let Some(tag) = &l.tag {
        let image = oci.image(tag).await.map_err(|e| {
            if e.code == "notFound" {
                lookup_err("noMatchingVersion", format!("No tag named {tag}"))
            } else {
                e
            }
        })?;
        // Finding the version behind the tag is optional.
        let version = floating_version(&mut oci, &image).await.unwrap_or(None);
        (image, version)
    } else if let Some(floating) = oci.floating_image().await? {
        match floating_version(&mut oci, &floating).await? {
            Some(v) => (floating, Some(v)),
            None => {
                let versions: Vec<String> = oci
                    .list_tags()
                    .await?
                    .into_iter()
                    .filter(|t| is_plain_version_tag(t))
                    .collect();
                let candidates = to_candidates(&versions);
                let newer = match pick_highest_version_tag(candidates.iter()) {
                    Some(t) => Some(oci.image(&t.name).await?).filter(|i| {
                        i.created_at.unwrap_or_default() >= floating.created_at.unwrap_or_default()
                    }),
                    None => None,
                };
                (newer.unwrap_or(floating), None)
            }
        }
    } else {
        (tagged_image(&mut oci, &l.identifier, None).await?, None)
    };
    let source = github_repo_from_url(
        image
            .labels
            .get("org.opencontainers.image.source")
            .and_then(Value::as_str),
    );
    let project_url = format!(
        "https://github.com/{}",
        source.unwrap_or_else(|| format!("{owner}/{package}"))
    );
    let release = Release {
        latest_release: version.clone().unwrap_or_else(|| image.tag.clone()),
        latest_release_at: Some(image.created_at.unwrap_or_else(Utc::now)),
        resolved_from_tag: version.map(|_| image.tag.clone()),
        release_url: Some(format!("{project_url}/pkgs/container/{}", enc(&package))),
        ..Default::default()
    };
    let description = image
        .labels
        .get("org.opencontainers.image.description")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok((
        release,
        Details {
            project_url: Some(project_url),
            project_description: description,
            ..Default::default()
        },
    ))
}

async fn lookup(http: &Http, p: Provider, l: &Lookup) -> LR<(Release, Details)> {
    match p {
        Provider::Github => github(http, l).await,
        Provider::Gitlab => gitlab(http, l).await,
        Provider::Codeberg => codeberg(http, l).await,
        Provider::Npm => npm(http, l).await,
        Provider::DockerHub => docker_hub(http, l).await,
        Provider::Quay => quay(http, l).await,
        Provider::LinuxServerIo => linuxserver(http, l).await,
        Provider::Ghcr => ghcr(http, l).await,
    }
}

// --- caching and running versions ----------------------------------------------------------------

/// The latest release, cached like Homarr: six hours when found, an hour for errors that
/// won't fix themselves, not at all for rate limits and surprises (but then a stale answer
/// from the last day is used if there is one).
async fn latest(client: reqwest::Client, repo: &Repo, p: Provider) -> Value {
    let lookup_v = match create_lookup(repo, p) {
        Ok(l) => l,
        Err(e) => return json!({ "success": false, "error": e }),
    };
    let key = format!(
        "releases:{}:{}:{}:{:?}:{}:{}:{}",
        p.key(),
        lookup_v.base_url,
        repo.identifier,
        repo.precision,
        repo.prefix,
        repo.suffix,
        repo.exclude_prereleases
    );
    let peek = |k: String, ttl: u64| {
        integrations::cached::<Value, _>(k, Duration::from_secs(ttl), async {
            Err(Error::Unsupported)
        })
    };
    if let Ok(v) = peek(format!("{key}:err"), 3600).await {
        return v;
    }
    let http = Http { client };
    let ok = integrations::cached::<Value, _>(
        format!("{key}:ok"),
        Duration::from_secs(6 * 3600),
        async {
            match lookup(&http, p, &lookup_v).await {
                Ok((release, details)) => {
                    let mut v = serde_json::to_value(details).unwrap_or_default();
                    if let (Some(o), Ok(Value::Object(r))) =
                        (v.as_object_mut(), serde_json::to_value(release))
                    {
                        o.extend(r);
                    }
                    Ok(v)
                }
                Err(e) => Err(Error::Other(serde_json::to_string(&e).unwrap_or_default())),
            }
        },
    )
    .await;
    match ok {
        Ok(data) => json!({ "success": true, "data": data }),
        Err(Error::Other(s)) => {
            let e: Value =
                serde_json::from_str(&s).unwrap_or(json!({ "code": "unexpected", "message": s }));
            let transient = matches!(e["code"].as_str(), Some("rateLimited" | "unexpected"));
            if transient {
                if let Ok(stale) = peek(format!("{key}:ok"), 24 * 3600).await {
                    return json!({ "success": true, "data": stale });
                }
                return json!({ "success": false, "error": e });
            }
            let answer = json!({ "success": false, "error": e });
            let a = answer.clone();
            let _ = integrations::cached::<Value, _>(
                format!("{key}:err"),
                Duration::from_secs(3600),
                async move { Ok(a) },
            )
            .await;
            answer
        }
        Err(e) => {
            json!({ "success": false, "error": { "code": "unexpected", "message": e.to_string() } })
        }
    }
}

/// `^v?(\d+(\.\d+)*)(-ls\d+)?$` (case-insensitive) → the numeric parts.
fn running_version_parts(v: &str) -> Option<Vec<u64>> {
    let v = v.trim();
    let v = v
        .strip_prefix('v')
        .or_else(|| v.strip_prefix('V'))
        .unwrap_or(v);
    let lower = v.to_ascii_lowercase();
    let core = match lower.rfind("-ls") {
        Some(i) if i + 3 < lower.len() && lower[i + 3..].bytes().all(|b| b.is_ascii_digit()) => {
            &v[..i]
        }
        _ => v,
    };
    let parts: Vec<&str> = core.split('.').collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    parts.iter().map(|p| p.parse().ok()).collect()
}

/// Homarr's isVersionUpToDate. None when the formats can't be compared.
pub fn is_version_up_to_date(running: &str, latest: &str) -> Option<bool> {
    let (r, l) = (
        running_version_parts(running)?,
        running_version_parts(latest)?,
    );
    let calendar = |p: &[u64]| p.first().copied().unwrap_or(0) >= 1900;
    if calendar(&r) != calendar(&l) {
        return None;
    }
    if calendar(&r) && (r.len() == 1) != (l.len() == 1) {
        return None;
    }
    for i in 0..r.len().max(l.len()) {
        let (a, b) = (
            r.get(i).copied().unwrap_or(0),
            l.get(i).copied().unwrap_or(0),
        );
        if a != b {
            return Some(a > b);
        }
    }
    Some(true)
}

// --- loading ------------------------------------------------------------------------------------------

async fn data(c: Arc<WidgetCtx>) -> Result<Value, String> {
    let repos = parse_repositories(&c.options["repositories"]);
    // Running versions of the attached integrations that some repository links to.
    let linked: Vec<_> = c
        .integrations
        .iter()
        .filter(|a| {
            repos.iter().any(|r| {
                r.integrations
                    .iter()
                    .any(|n| n == &a.id || n.eq_ignore_ascii_case(&a.name))
            })
        })
        .collect();
    let versions = c
        .each(
            &REGISTRY.version,
            "version",
            Duration::from_secs(300),
            |f, ctx| f(ctx),
        )
        .await;
    let versions: Vec<(String, String, String, Option<String>)> = linked
        .iter()
        .filter_map(|a| {
            let r = versions.iter().find(|v| v.integration.id == a.id)?;
            Some((
                a.id.clone(),
                a.name.clone(),
                a.kind.clone(),
                r.data.as_ref().map(|d| d.version.clone()),
            ))
        })
        .collect();
    let service_errors: Vec<Value> = c
        .integrations
        .iter()
        .filter(|a| linked.iter().any(|l| l.id == a.id))
        .filter_map(|a| {
            let e = versions
                .iter()
                .find(|v| v.0 == a.id)
                .is_none_or(|v| v.3.is_none());
            e.then(|| json!({ "integrationId": a.id, "integrationName": a.name }))
        })
        .collect();

    let entries = join_all(repos.iter().map(|repo| {
        let client = c.st.client.clone();
        let versions = &versions;
        async move {
            let mut entry = json!({
                "id": repo.id,
                "name": repo.name.clone().unwrap_or_else(|| repo.identifier.clone()),
                "identifier": repo.identifier,
                "iconUrl": repo.icon_url,
                "provider": repo.provider.map(|p| json!({ "kind": p.key(), "name": p.name(), "iconUrl": p.icon() })),
                "integrations": [],
            });
            let Some(p) = repo.provider else {
                entry["result"] = json!({ "success": false, "error": { "code": "noProviderSelected" } });
                return entry;
            };
            let result = latest(client, repo, p).await;
            let latest_version = result["data"]["latestRelease"].as_str().unwrap_or("").to_string();
            entry["integrations"] = Value::Array(
                versions
                    .iter()
                    .filter(|(id, name, _, _)| repo.integrations.iter().any(|n| n == id || n.eq_ignore_ascii_case(name)))
                    .filter_map(|(id, name, kind, v)| {
                        let v = v.as_ref()?;
                        Some(json!({ "id": id, "kind": kind, "name": name, "version": v, "isUpToDate": is_version_up_to_date(v, &latest_version) }))
                    })
                    .collect(),
            );
            entry["result"] = result;
            entry
        }
    }))
    .await;
    Ok(json!({ "entries": entries, "serviceErrors": service_errors }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(name: &str, day: u32, digest: Option<&str>) -> RegistryTag {
        RegistryTag {
            name: name.into(),
            date: date(&json!(format!("2026-01-{day:02}T00:00:00Z"))),
            digest: digest.map(str::to_string),
        }
    }

    #[test]
    fn parses_settings_lines_and_objects() {
        let r = parse_line(r#"github:homarr-labs/homarr name="Homarr dashboard" prefix=v precision=3 stable integration=Sonarr"#).unwrap();
        assert_eq!(r.provider, Some(Provider::Github));
        assert_eq!(r.identifier, "homarr-labs/homarr");
        assert_eq!(r.name.as_deref(), Some("Homarr dashboard"));
        assert_eq!((r.prefix.as_str(), r.precision), ("v", Some(3)));
        assert!(r.exclude_prereleases);
        assert_eq!(r.integrations, vec!["Sonarr".to_string()]);
        assert_eq!(r.id, "github:homarr-labs/homarr");
        let d = parse_line("dockerHub:linuxserver/sonarr:develop").unwrap();
        assert_eq!(d.identifier, "linuxserver/sonarr:develop");
        assert!(parse_line("nonsense").unwrap().provider.is_none());
        let o = parse_object(&json!({ "id": "x1", "provider": "npm", "identifier": "react", "versionFilter": { "prefix": "", "precision": 2 } })).unwrap();
        assert_eq!(
            (o.provider, o.precision, o.id.as_str()),
            (Some(Provider::Npm), Some(2), "x1")
        );
        assert_eq!(
            parse_repositories(
                &json!(["npm:react", "npm:react", { "identifier": "a/b", "provider": "github" }])
            )
            .len(),
            2
        );
    }

    /// Homarr's `releaseVersionFilterSchema`: precision is a whole number from 0 to 64. A
    /// saved filter outside that gives no filter instead of a pattern of unbounded size.
    #[test]
    fn version_filter_precision_is_bounded() {
        let precision = |p: Value| {
            parse_object(&json!({ "provider": "github", "identifier": "a/b", "versionFilter": { "prefix": "v", "precision": p } }))
                .unwrap()
                .precision
        };
        assert_eq!(precision(json!(0)), Some(0));
        assert_eq!(precision(json!(3)), Some(3));
        assert_eq!(precision(json!(3.0)), Some(3));
        assert_eq!(precision(json!(64)), Some(64));
        for bad in [
            json!(65),
            json!(1_000_000_000),
            json!(-1),
            json!(2.5),
            json!("3"),
            json!(null),
        ] {
            assert_eq!(precision(bad.clone()), None, "{bad}");
        }
        assert_eq!(
            parse_line("github:a/b precision=64").unwrap().precision,
            Some(64)
        );
        assert_eq!(
            parse_line("github:a/b precision=65").unwrap().precision,
            None
        );
    }

    #[test]
    fn version_filter_sources_escape_prefix_and_suffix() {
        let p = VersionPattern {
            prefix: "release.(".into(),
            precision: 2,
            suffix: "+build".into(),
        };
        assert_eq!(p.source(), "^release\\.\\([0-9]+\\.[0-9]+\\+build$");
        assert!(p.test("release.(1.2+build"));
    }

    #[test]
    fn version_filters_match_like_homarrs_regex() {
        let p = VersionPattern {
            prefix: "v".into(),
            precision: 3,
            suffix: "".into(),
        };
        assert!(p.test("v1.2.3") && !p.test("v1.2") && !p.test("1.2.3") && !p.test("v1.2.3-beta"));
        assert_eq!(p.source(), "^v[0-9]+\\.[0-9]+\\.[0-9]+$");
        let s = VersionPattern {
            prefix: "".into(),
            precision: 2,
            suffix: "-alpine".into(),
        };
        assert!(s.test("3.19-alpine") && !s.test("3.19"));
    }

    #[test]
    fn classifies_tags() {
        assert!(
            is_plain_version_tag("v1.2.3")
                && is_plain_version_tag("2024")
                && !is_plain_version_tag("12345")
                && !is_plain_version_tag("1.2-ls3")
        );
        assert!(is_version_prefixed_tag("1.2-ls3") && !is_version_prefixed_tag("latest"));
        assert!(
            is_version_like_tag("v12")
                && is_version_like_tag("release-1.2")
                && !is_version_like_tag("develop")
        );
        let mut tags = vec!["1.9.0", "1.10.0", "v1.2"];
        tags.sort_by(|l, r| by_highest_version(l, r));
        assert_eq!(tags, vec!["1.10.0", "1.9.0", "v1.2"]);
    }

    #[test]
    fn resolves_floating_registry_tags() {
        let tags = vec![
            tag("latest", 10, Some("sha:a")),
            tag("4.0.1", 10, Some("sha:a")),
            tag("4", 10, Some("sha:a")),
            tag("4.0.0", 5, Some("sha:b")),
            tag("develop", 11, Some("sha:c")),
        ];
        let r = select_registry_release(&tags, "x", None, None).unwrap();
        assert_eq!(
            (r.latest_release.as_str(), r.resolved_from_tag.as_deref()),
            ("4.0.1", Some("latest"))
        );
        let p = VersionPattern {
            prefix: "".into(),
            precision: 3,
            suffix: "".into(),
        };
        assert_eq!(
            select_registry_release(&tags, "x", Some(&p), None)
                .unwrap()
                .latest_release,
            "4.0.1"
        );
        assert_eq!(
            select_registry_release(&tags, "x", None, Some("develop"))
                .unwrap()
                .latest_release,
            "develop"
        );
        assert_eq!(
            select_registry_release(&tags, "x", None, Some("nope"))
                .unwrap_err()
                .code,
            "noMatchingVersion"
        );
        // No floating tag: the highest plain version.
        let plain = vec![
            tag("1.0.0", 1, None),
            tag("2.0.0", 2, None),
            tag("nightly", 3, None),
        ];
        assert_eq!(
            select_registry_release(&plain, "x", None, None)
                .unwrap()
                .latest_release,
            "2.0.0"
        );
        assert_eq!(
            select_registry_release(&[], "x", None, None)
                .unwrap_err()
                .code,
            "noReleasesFound"
        );
    }

    #[test]
    fn maps_provider_answers() {
        let gh = json!([
            { "tag_name": "v1.3.0-beta", "published_at": "2026-02-01T00:00:00Z", "draft": false, "prerelease": true, "html_url": "u3", "body": "b" },
            { "tag_name": "v1.2.0", "published_at": "2026-01-01T00:00:00Z", "draft": false, "prerelease": false, "html_url": "u2", "body": "notes" },
            { "tag_name": "v9", "published_at": null, "draft": true }
        ]);
        let releases = github_releases(gh.as_array().unwrap());
        assert_eq!(releases.len(), 2);
        assert_eq!(
            select_newest_release(releases.clone(), None, false)
                .unwrap()
                .latest_release,
            "v1.3.0-beta"
        );
        let stable = select_newest_release(releases, None, true).unwrap();
        assert_eq!(
            (
                stable.latest_release.as_str(),
                stable.release_url.as_deref()
            ),
            ("v1.2.0", Some("u2"))
        );

        let gl = json!([{ "tag_name": "v2", "released_at": "2099-01-01T00:00:00Z", "_links": { "self": "s" } }, { "tag_name": "v1", "released_at": null }]);
        let gl = gitlab_releases(gl.as_array().unwrap(), Utc::now());
        assert_eq!(gl.len(), 1);
        assert_eq!(gl[0].is_pre_release, Some(true));

        let cb = json!([{ "tag_name": "1.0", "published_at": "2026-01-01T00:00:00Z", "url": "api", "body": "", "prerelease": false }]);
        assert_eq!(
            codeberg_releases(cb.as_array().unwrap())[0]
                .release_url
                .as_deref(),
            Some("api")
        );

        let pkg = json!({
            "name": "@scope/pkg",
            "time": { "created": "2020-01-01T00:00:00Z", "modified": "2026-01-01T00:00:00Z", "1.0.0": "2025-01-01T00:00:00Z", "2.0.0-rc.1": "2026-01-01T00:00:00Z", "1.1.0": "2025-06-01T00:00:00Z" },
            "dist-tags": { "latest": "1.1.0" },
            "versions": { "1.1.0": { "description": "A package" } }
        });
        let r = npm_release(&pkg, "@scope/pkg", None).unwrap();
        assert_eq!(r.latest_release, "1.1.0");
        assert_eq!(
            r.release_url.as_deref(),
            Some("https://www.npmjs.com/package/%40scope%2Fpkg/v/1.1.0")
        );
        assert_eq!(r.release_description.as_deref(), Some("A package"));
        let any = VersionPattern {
            prefix: "".into(),
            precision: 3,
            suffix: "".into(),
        };
        assert_eq!(
            npm_release(&pkg, "x", Some(&any)).unwrap().latest_release,
            "1.1.0"
        );

        let quay = json!({ "tags": {
            "latest": { "name": "latest", "last_modified": "Thu, 19 Nov 2026 18:01:52 -0000", "manifest_digest": "sha256:a" },
            "v1.13.1": { "name": "v1.13.1", "last_modified": "Thu, 19 Nov 2026 18:01:41 -0000", "manifest_digest": "sha256:a" }
        } });
        let tags = quay_tags(&quay);
        assert_eq!(tags.len(), 2);
        let r = select_registry_release(&tags, "x", None, None).unwrap();
        assert_eq!(
            (r.latest_release.as_str(), r.resolved_from_tag.as_deref()),
            ("v1.13.1", Some("latest"))
        );
    }

    #[test]
    fn splits_registry_references() {
        assert_eq!(
            split_reference(
                Provider::DockerHub,
                "docker.io/library/nginx:1.27@sha256:abc"
            ),
            ("library/nginx".into(), Some("1.27".into()))
        );
        assert_eq!(
            split_reference(Provider::Ghcr, "ghcr.io/owner/pkg"),
            ("owner/pkg".into(), None)
        );
        assert_eq!(
            split_reference(Provider::Github, "a/b:c"),
            ("a/b:c".into(), None)
        );
        let repo = parse_line("linuxServerIO:linuxserver/sonarr:develop").unwrap();
        assert_eq!(
            create_lookup(&repo, Provider::LinuxServerIo)
                .err()
                .unwrap()
                .code,
            "invalidIdentifier"
        );
        let repo = parse_line("dockerHub:nginx:1.27").unwrap();
        assert_eq!(create_lookup(&repo, Provider::DockerHub).unwrap().tag, None);
        assert_eq!(
            next_tags_path(Some("</v2/o/p/tags/list?last=x&n=1000>; rel=\"next\"")).as_deref(),
            Some("tags/list?last=x&n=1000")
        );
    }

    #[test]
    fn compares_running_versions() {
        assert_eq!(is_version_up_to_date("4.0.1", "v4.0.1"), Some(true));
        assert_eq!(is_version_up_to_date("4.0.0.2", "4.0.1"), Some(false));
        assert_eq!(is_version_up_to_date("4.1", "4.0.9"), Some(true));
        assert_eq!(is_version_up_to_date("4.0.1-ls325", "4.0.1"), Some(true));
        assert_eq!(is_version_up_to_date("2026.1.2", "4.0.0"), None);
        assert_eq!(is_version_up_to_date("20260102", "2026.01.02"), None);
        assert_eq!(is_version_up_to_date("1.0-beta", "1.0"), None);
        assert_eq!(enc("a b/c@"), "a%20b%2Fc%40");
        assert_eq!(
            github_repo_from_url(Some("https://github.com/o/r.git")).as_deref(),
            Some("o/r")
        );
    }
}
