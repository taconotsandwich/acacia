//! Rust naming policy checks and public-API name list generation.
//!
//! Covers C ABI symbol spelling from `crates/*/api/*.toml` descriptors,
//! 2D/3D spelling in crate and module names, absence of `#[deprecated]`,
//! vague error variants, `#[doc(hidden)]` on script items outside
//! `pub mod __private`, the facade's by-name modules carrying every item of
//! the `script` modules they draw from, and generating and checking
//! freshness of `.config/rust-public-api.tsv` via `cargo-public-api`.

mod acronym;
pub mod c_abi;
pub mod deprecated;
pub mod derive_attributes;
pub mod dimension_names;
pub mod facade_modules;
pub mod rust_public_api;
pub mod script_crates;
pub mod script_module;
pub mod script_seed;
pub mod script_surface_audit;
pub mod type_alias;
pub mod vague_error_variant;

#[cfg(test)]
#[path = "../tests/naming_policy/mod.rs"]
mod tests;

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

/// One naming policy finding.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Violation {
    /// Short stable rule identifier.
    pub rule: &'static str,
    /// Workspace-relative file path or crate name.
    pub location: String,
    /// Offending symbol, crate, module, or item description.
    pub subject: String,
    /// Human-readable explanation of what broke the rule.
    pub message: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] {} ({}): {}",
            self.rule, self.location, self.subject, self.message
        )
    }
}

/// Aggregated findings for a single rule.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RuleReport {
    pub rule: &'static str,
    pub violations: Vec<Violation>,
}

impl RuleReport {
    pub fn new(rule: &'static str, mut violations: Vec<Violation>) -> Self {
        violations.sort();
        violations.dedup();
        Self { rule, violations }
    }

    /// Top locations sorted by descending finding count, then path.
    pub fn top_locations(&self, limit: usize) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for violation in &self.violations {
            *counts.entry(violation.location.clone()).or_default() += 1;
        }
        let mut pairs: Vec<(String, usize)> = counts.into_iter().collect();
        pairs.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
        pairs.truncate(limit);
        pairs
    }
}

/// Run all Rust naming policy rules over the workspace at `root`.
pub fn run_all_rules(root: &Path) -> Result<Vec<RuleReport>, String> {
    let c_abi_violations = c_abi::check_workspace(root)?;
    let dim_violations = dimension_names::check_workspace(root)?;
    let dep_violations = deprecated::check_workspace(root)?;
    let vague_err_violations = vague_error_variant::check_workspace(root)?;
    let script_crates = script_module::discover_script_crates(root)?;
    let doc_hidden_violations = script_surface_audit::doc_hidden::check_doc_hidden_workspace(root, &script_crates)?;
    let facade_violations = facade_modules::check_workspace(root, &script_crates)?;
    Ok(vec![
        RuleReport::new(acronym::RULE_ID, acronym::check_workspace(root)?),
        RuleReport::new(c_abi::RULE_ID, c_abi_violations),
        RuleReport::new(dimension_names::RULE_ID, dim_violations),
        RuleReport::new(deprecated::RULE_ID, dep_violations),
        RuleReport::new(vague_error_variant::RULE_ID, vague_err_violations),
        RuleReport::new(script_surface_audit::RULE_DOC_HIDDEN, doc_hidden_violations),
        RuleReport::new(facade_modules::RULE_ID, facade_violations),
    ])
}
