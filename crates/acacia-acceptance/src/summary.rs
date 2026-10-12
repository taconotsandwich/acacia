use std::{io::Write, path::Path};

use acacia_validation::acceptance_summary::AcceptanceSummary;

use crate::{acceptance_catalog, review_feature_corpus, FeatureCorpusSnapshot};

const USAGE: &str = "usage: acacia-acceptance summary <out.json>";

/// The summary of the reviewed feature corpus under `root` that the formal
/// catalog binds to its acceptance requirement.
pub fn acceptance_summary(root: &Path) -> Result<AcceptanceSummary, String> {
    let feature_path = root.join("crates/acacia-acceptance/tests/features");
    let snapshot = FeatureCorpusSnapshot::capture(feature_path)
        .map_err(|error| format!("capture reviewed feature corpus for formal catalog: {error}"))?;
    let reviewed = review_feature_corpus(root, snapshot)
        .map_err(|error| format!("review feature corpus for formal catalog: {error}"))?;
    let feature_revision = reviewed.digest().as_str();
    let acceptance = acceptance_catalog(&reviewed, feature_revision)
        .map_err(|error| format!("build reviewed acceptance catalog: {error}"))?;
    let acceptance_digest = acceptance
        .digest()
        .map_err(|error| format!("digest reviewed acceptance catalog: {error}"))?;
    Ok(AcceptanceSummary {
        acceptance_digest,
        feature_corpus_digest: reviewed.digest().clone(),
        definitions: reviewed.metadata().len(),
        executions: reviewed
            .metadata()
            .iter()
            .map(|metadata| metadata.execution_ids().len())
            .sum(),
    })
}

/// Writes the workspace's acceptance summary as canonical JSON to the one
/// path argument, replacing it atomically.
pub fn write_acceptance_summary(args: &[String]) -> Result<(), String> {
    let [path] = args else {
        return Err(USAGE.to_owned());
    };
    let root = crate::workspace_root()?;
    let summary = acceptance_summary(&root)?;
    let bytes = serde_json::to_vec(&summary)
        .map_err(|error| format!("encode acceptance summary: {error}"))?;
    persist(&root.join(path), &bytes)
}

fn persist(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("acceptance summary has no parent: {}", path.display()))?;
    std::fs::create_dir_all(parent).map_err(|error| {
        format!(
            "create acceptance summary directory {}: {error}",
            parent.display()
        )
    })?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|error| {
        format!(
            "create temporary acceptance summary in {}: {error}",
            parent.display()
        )
    })?;
    temporary.write_all(bytes).map_err(|error| {
        format!(
            "write temporary acceptance summary for {}: {error}",
            path.display()
        )
    })?;
    temporary.as_file().sync_all().map_err(|error| {
        format!(
            "sync temporary acceptance summary for {}: {error}",
            path.display()
        )
    })?;
    temporary.persist(path).map_err(|error| {
        format!(
            "persist acceptance summary {}: {}",
            path.display(),
            error.error
        )
    })?;
    Ok(())
}

#[cfg(test)]
#[path = "tests/summary/mod.rs"]
mod tests;
