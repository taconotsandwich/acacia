use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{ActionDisposition, CatalogProjection};
use serde_json::{Value, json};

use acacia_dev_catalog::step_catalog::full_catalog_steps;

use crate::formal::live_projection;

#[path = "actions/catalog.rs"]
mod catalog;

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
    pub(crate) id: &'static str,
    pub(crate) category: &'static str,
    pub(crate) action: &'static str,
    pub(crate) cases: &'static [CaseKind],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ActionCoverage {
    pub(crate) action_id: String,
    pub(crate) status: ActionDisposition,
    pub(crate) evidence_ids: Vec<String>,
    pub(crate) requirement_ids: Vec<String>,
    pub(crate) step_ids: Vec<String>,
    pub(crate) tiers: Vec<String>,
}

#[derive(Clone, Copy)]
pub(crate) struct ActionCatalog {
    groups: &'static [&'static [ActionSpec]],
}

type ActionIter = std::iter::Flatten<std::iter::Copied<std::slice::Iter<'static, &'static [ActionSpec]>>>;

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

const COVERED_MEANING: &str = "reviewed evidence binding; not scenario-level semantic proof";

/// The tiers that gather other tiers' steps.
const AGGREGATE_TIERS: &[&str] = &[
    "any",
    "any-dev-only-host",
    "dev-only-host",
    "host",
    "macos",
    "linux",
    "web",
    "no-std",
    "net",
];

const fn action(
    id: &'static str,
    category: &'static str,
    action: &'static str,
    cases: &'static [CaseKind],
) -> ActionSpec {
    ActionSpec {
        id,
        category,
        action,
        cases,
    }
}

struct CoverageContext {
    projection: CatalogProjection,
    tiers_by_step: BTreeMap<String, BTreeSet<String>>,
}

impl CoverageContext {
    fn load() -> Result<Self, String> {
        Ok(Self {
            projection: live_projection()?,
            tiers_by_step: tiers_by_step()?,
        })
    }

    fn coverage(&self, spec: &ActionSpec) -> Result<ActionCoverage, String> {
        let projected = self
            .projection
            .action(spec.id)
            .ok_or_else(|| format!("formal action `{}` is absent from catalog projection", spec.id))?;
        let evidence = projected.evidence_ids.iter().collect::<BTreeSet<_>>();
        let step_ids = self
            .projection
            .verifier_steps()
            .iter()
            .filter(|step| step.evidence_ids.iter().any(|id| evidence.contains(id)))
            .map(|step| step.step_id.clone())
            .collect::<Vec<_>>();
        let tiers = step_ids
            .iter()
            .flat_map(|step_id| self.tiers_by_step.get(step_id).into_iter().flatten())
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Ok(ActionCoverage {
            action_id: projected.action_id.clone(),
            status: projected.disposition,
            evidence_ids: projected.evidence_ids.iter().map(|id| id.as_str().to_owned()).collect(),
            requirement_ids: projected
                .requirement_ids
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
            step_ids,
            tiers,
        })
    }
}

#[cfg(test)]
pub(crate) fn action_coverage(spec: &ActionSpec) -> Result<ActionCoverage, String> {
    CoverageContext::load()?.coverage(spec)
}

pub(crate) fn actions_json() -> Result<Value, String> {
    let context = CoverageContext::load()?;
    let actions = ACTIONS
        .iter()
        .map(|spec| action_json(spec, &context))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({
        "coverageModel": {
            "catalogCompleteness": "partial",
            "coveredMeans": COVERED_MEANING,
            "scenarioLevelSemanticProof": false,
        },
        "actions": actions,
    }))
}

fn action_json(spec: &ActionSpec, context: &CoverageContext) -> Result<Value, String> {
    let coverage = context.coverage(spec)?;
    Ok(json!({
        "category": spec.category,
        "action": spec.action,
        "cases": spec.cases.iter().map(|case| case.label()).collect::<Vec<_>>(),
        "coverage": {
            "actionId": coverage.action_id,
            "status": disposition_label(coverage.status),
            "evidenceIds": coverage.evidence_ids,
            "requirementIds": coverage.requirement_ids,
            "stepIds": coverage.step_ids,
            "tiers": coverage.tiers,
        },
    }))
}

pub(crate) fn print_actions(show_coverage: bool) -> Result<(), String> {
    let context = show_coverage.then(CoverageContext::load).transpose()?;
    if show_coverage {
        println!("coverage model: partial; covered means {COVERED_MEANING}");
    }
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
        if let Some(context) = &context {
            let coverage = context.coverage(spec)?;
            println!(
                "    coverage: {} ({})",
                disposition_label(coverage.status),
                coverage.action_id
            );
            println!("    evidence: {}", list(&coverage.evidence_ids));
            println!("    requirements: {}", list(&coverage.requirement_ids));
            println!("    steps: {}", list(&coverage.step_ids));
            println!("    tiers: {}", list(&coverage.tiers));
        }
    }
    Ok(())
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

fn disposition_label(disposition: ActionDisposition) -> &'static str {
    match disposition {
        ActionDisposition::Covered => "covered",
        ActionDisposition::Deferred => "deferred",
        ActionDisposition::NotImplemented => "not-implemented",
    }
}

/// Each step's tiers, apart from the aggregate ones.
fn tiers_by_step() -> Result<BTreeMap<String, BTreeSet<String>>, String> {
    let root = acacia_dev_support::workspace_root().map_err(|error| error.to_string())?;
    let steps = full_catalog_steps(&root).map_err(|error| error.to_string())?;
    Ok(steps
        .into_iter()
        .map(|step| {
            let tiers = step
                .tiers
                .into_iter()
                .filter(|tier| !AGGREGATE_TIERS.contains(&tier.as_str()))
                .collect();
            (step.id, tiers)
        })
        .collect())
}

fn list(values: &[String]) -> String {
    if values.is_empty() {
        "none".to_owned()
    } else {
        values.join(", ")
    }
}
