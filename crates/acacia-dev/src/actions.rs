use serde_json::{json, Value};

#[path = "actions/catalog.rs"]
mod catalog;
#[path = "actions/coverage_map.rs"]
mod coverage_map;

pub(crate) use coverage_map::action_coverage;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CaseKind {
    Success,
    Failure,
    UndoRedo,
    State,
    Replay,
    Artifact,
    Unavailable,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ActionSpec {
    pub(crate) category: &'static str,
    pub(crate) action: &'static str,
    pub(crate) cases: &'static [CaseKind],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CoverageStatus {
    Covered,
    Deferred,
    NotImplemented,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ActionCoverage {
    pub(crate) status: CoverageStatus,
    pub(crate) tiers: &'static [&'static str],
    pub(crate) detail: &'static str,
}

pub(crate) const TIERS_NONE: &[&str] = &[];
pub(crate) const TIERS_EDITOR: &[&str] = &["editor"];
pub(crate) const TIERS_EDITOR_REPLAY: &[&str] = &["editor", "replay"];
pub(crate) const TIERS_EDITOR_CORECLR_DOGFOOD_RUNTIME: &[&str] =
    &["editor", "coreclr", "dogfood-runtime"];
pub(crate) const TIERS_UI_DOC_EDITOR: &[&str] = &["ui-doc", "editor"];
pub(crate) const TIERS_INPUT_CORECLR: &[&str] = &["input", "coreclr"];
pub(crate) const TIERS_VIEWPORT: &[&str] = &["viewport"];
pub(crate) const TIERS_VIEWPORT_GPU_SHELL: &[&str] = &["viewport", "gpu-shell"];
pub(crate) const TIERS_TILEMAP: &[&str] = &["tilemap"];
pub(crate) const TIERS_REPLAY: &[&str] = &["replay"];
pub(crate) const TIERS_CORECLR_DOGFOOD_RUNTIME: &[&str] = &["coreclr", "dogfood-runtime"];
pub(crate) const TIERS_GPU_RUNTIME: &[&str] = &["gpu-runtime"];
pub(crate) const TIERS_RELEASE: &[&str] = &["release"];
pub(crate) const TIERS_UI_LINUX: &[&str] = &["ui-linux"];
pub(crate) const TIERS_UI_MAC: &[&str] = &["ui-mac"];
pub(crate) const TIERS_NATIVE_UI: &[&str] = &["ui-linux", "ui-mac"];
pub(crate) const TIERS_DOGFOOD: &[&str] = &["dogfood"];
pub(crate) const TIERS_DOGFOOD_RUNTIME: &[&str] = &["dogfood-runtime"];
pub(crate) const UNMAPPED_COVERAGE_DETAIL: &str =
    "No local verifier mapping has been recorded for this action.";

#[derive(Clone, Copy)]
pub(crate) struct ActionCatalog {
    groups: &'static [&'static [ActionSpec]],
}

type ActionIter =
    std::iter::Flatten<std::iter::Copied<std::slice::Iter<'static, &'static [ActionSpec]>>>;

impl ActionCatalog {
    const fn new(groups: &'static [&'static [ActionSpec]]) -> Self {
        Self { groups }
    }

    pub(crate) fn iter(self) -> ActionIter {
        self.groups.iter().copied().flatten()
    }

    #[cfg(test)]
    pub(crate) fn len(self) -> usize {
        self.groups.iter().map(|group| group.len()).sum()
    }
}

impl IntoIterator for ActionCatalog {
    type Item = &'static ActionSpec;
    type IntoIter = ActionIter;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub(crate) const ACTIONS: ActionCatalog = ActionCatalog::new(catalog::GROUPS);

const fn action(
    category: &'static str,
    action: &'static str,
    cases: &'static [CaseKind],
) -> ActionSpec {
    ActionSpec {
        category,
        action,
        cases,
    }
}

pub(crate) fn actions_json() -> Value {
    json!({
        "actions": ACTIONS.iter().map(action_json).collect::<Vec<_>>(),
    })
}

fn action_json(spec: &ActionSpec) -> Value {
    let coverage = action_coverage(spec);
    json!({
        "category": spec.category,
        "action": spec.action,
        "cases": spec.cases.iter().map(|case| case.label()).collect::<Vec<_>>(),
        "coverage": {
            "status": coverage.status.label(),
            "tiers": coverage.tiers.to_vec(),
            "detail": coverage.detail,
        },
    })
}

pub(crate) fn print_actions(show_coverage: bool) {
    let mut current = "";
    for spec in ACTIONS {
        if spec.category != current {
            current = spec.category;
            println!("{current}:");
        }
        let cases = spec
            .cases
            .iter()
            .map(|case| case.label())
            .collect::<Vec<_>>()
            .join(", ");
        println!("  - {} [{}]", spec.action, cases);
        if show_coverage {
            let coverage = action_coverage(spec);
            println!(
                "    coverage: {} via {}",
                coverage.status.label(),
                tier_list(coverage.tiers)
            );
            println!("    detail: {}", coverage.detail);
        }
    }
}

impl CaseKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Success => "success",
            Self::Failure => "failure",
            Self::UndoRedo => "undo-redo",
            Self::State => "state",
            Self::Replay => "replay",
            Self::Artifact => "artifact",
            Self::Unavailable => "unavailable",
        }
    }

    #[cfg(test)]
    pub(crate) fn is_non_happy_path(self) -> bool {
        !matches!(self, Self::Success)
    }
}

impl CoverageStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Covered => "covered",
            Self::Deferred => "deferred",
            Self::NotImplemented => "not-implemented",
        }
    }
}

fn tier_list(tiers: &[&str]) -> String {
    if tiers.is_empty() {
        "none".to_string()
    } else {
        tiers.join(", ")
    }
}
