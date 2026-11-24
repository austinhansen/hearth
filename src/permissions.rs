//! Permissions, as in Homarr: global permissions granted to groups, plus per-board and
//! per-integration permissions granted to users or groups.

use std::collections::BTreeSet;

/// Global permissions a group can hold, in the order the UI lists them.
pub const GROUP_PERMISSIONS: &[(&str, &[(&str, &str)])] = &[
    (
        "Boards",
        &[
            ("board-create", "Create boards"),
            ("board-view-all", "View all boards"),
            ("board-modify-all", "Change all boards"),
            ("board-full-all", "Full access to all boards"),
        ],
    ),
    (
        "Apps",
        &[
            ("app-create", "Create apps"),
            ("app-use-all", "Use all apps"),
            ("app-modify-all", "Change all apps"),
            ("app-full-all", "Full access to all apps"),
        ],
    ),
    (
        "Integrations",
        &[
            ("integration-create", "Create integrations"),
            ("integration-use-all", "Use all integrations"),
            ("integration-interact-all", "Interact with all integrations"),
            ("integration-full-all", "Full access to all integrations"),
        ],
    ),
    (
        "Search engines",
        &[
            ("search-engine-create", "Create search engines"),
            ("search-engine-modify-all", "Change all search engines"),
            (
                "search-engine-full-all",
                "Full access to all search engines",
            ),
        ],
    ),
    (
        "Media",
        &[
            ("media-upload", "Upload media"),
            ("media-view-all", "View all media"),
            ("media-full-all", "Full access to all media"),
        ],
    ),
    ("Other", &[("other-view-logs", "View logs")]),
    ("Administration", &[("admin", "Administrator (everything)")]),
];

/// Holding the key implies holding every permission listed with it.
const IMPLIES: &[(&str, &[&str])] = &[
    ("board-modify-all", &["board-view-all"]),
    ("board-full-all", &["board-modify-all", "board-create"]),
    ("app-modify-all", &["app-create"]),
    ("app-full-all", &["app-modify-all", "app-use-all"]),
    ("integration-interact-all", &["integration-use-all"]),
    (
        "integration-full-all",
        &["integration-interact-all", "integration-create"],
    ),
    ("search-engine-modify-all", &["search-engine-create"]),
    ("search-engine-full-all", &["search-engine-modify-all"]),
    ("media-full-all", &["media-upload", "media-view-all"]),
    (
        "admin",
        &[
            "board-full-all",
            "app-full-all",
            "integration-full-all",
            "search-engine-full-all",
            "media-full-all",
            "other-view-logs",
        ],
    ),
];

pub fn is_known(p: &str) -> bool {
    GROUP_PERMISSIONS
        .iter()
        .any(|(_, ps)| ps.iter().any(|(k, _)| *k == p))
}

/// A set of permissions with everything they imply added.
pub fn expand<'a>(granted: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut todo: Vec<String> = granted.into_iter().map(str::to_string).collect();
    while let Some(p) = todo.pop() {
        if out.insert(p.clone()) {
            if let Some((_, more)) = IMPLIES.iter().find(|(k, _)| *k == p) {
                todo.extend(more.iter().map(|s| s.to_string()));
            }
        }
    }
    out
}

/// Board access levels, lowest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    View,
    Modify,
    Full,
}

impl Access {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "view" | "use" => Some(Access::View),
            "modify" | "interact" => Some(Access::Modify),
            "full" => Some(Access::Full),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_implies_everything_listed() {
        let all = expand(["admin"]);
        for (_, ps) in GROUP_PERMISSIONS {
            for (p, _) in *ps {
                assert!(all.contains(*p), "admin should imply {p}");
            }
        }
    }

    #[test]
    fn interact_implies_use_but_not_full() {
        let s = expand(["integration-interact-all"]);
        assert!(s.contains("integration-use-all"));
        assert!(!s.contains("integration-full-all"));
    }
}
