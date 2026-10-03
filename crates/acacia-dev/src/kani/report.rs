use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::Path};

#[derive(Deserialize, Serialize)]
pub(super) struct GroupReport {
    pub package: String,
    pub export: Value,
}

#[derive(Deserialize, Serialize)]
pub(super) struct Report {
    pub schema: u32,
    pub source: String,
    pub contract: Value,
    pub groups: Vec<GroupReport>,
}

pub(crate) fn qualify(root: &Path, bytes: &[u8]) -> Result<String, String> {
    let report: Report = serde_json::from_slice(bytes)
        .map_err(|error| format!("invalid classification proof report: {error}"))?;
    qualify_source(report, &super::source::whole_tree_source_identity(root)?)
}

fn qualify_source(report: Report, source: &str) -> Result<String, String> {
    qualify_identity(&report, source)?;
    if report.groups.len() != super::registry::GROUPS.len() {
        return Err("proof report has missing groups".into());
    }
    let mut count = 0;
    for (actual, expected) in report.groups.iter().zip(super::registry::GROUPS) {
        if actual.package != expected.package {
            return Err("proof report package order or identity differs from the registry".into());
        }
        let names: Vec<_> = expected.proofs.iter().map(|proof| proof.name).collect();
        super::export::qualify(
            &serde_json::to_vec(&actual.export).map_err(|error| error.to_string())?,
            &names,
        )?;
        count += names.len();
    }
    Ok(format!(
        "{count} nonvacuous bounded proofs; exact source, toolchain and harness contract qualified"
    ))
}

fn qualify_identity(report: &Report, source: &str) -> Result<(), String> {
    if report.schema != 1
        || report.contract != super::registry::contract()
        || report.source != source
    {
        return Err("proof report has stale source or an unexpected contract".into());
    }
    Ok(())
}

pub(super) fn save(root: &Path, report: &Report) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(report).map_err(|error| error.to_string())?;
    qualify(root, &bytes)?;
    fs::write(root.join(super::ARTIFACT), bytes).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report() -> Report {
        Report {
            schema: 1,
            source: "current".into(),
            contract: crate::kani::contract(),
            groups: Vec::new(),
        }
    }

    #[test]
    fn stale_sources_changed_scopes_and_incomplete_groups_are_rejected() {
        assert!(qualify_identity(&report(), "current").is_ok());
        assert!(qualify_identity(&report(), "changed").is_err());
        let mut changed = report();
        changed.contract["default_unwind"] = serde_json::json!(0);
        assert!(qualify_identity(&changed, "current").is_err());
        assert!(qualify_source(report(), "current").is_err());
    }
}
