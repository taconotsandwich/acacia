use serde::Deserialize;
use std::collections::BTreeSet;

use acacia_dev_support::dev_tools::PINS;

#[derive(Deserialize)]
struct Export {
    metadata: Metadata,
    tools: Tools,
    harness_metadata: Vec<Harness>,
    verification_results: Verification,
}

#[derive(Deserialize)]
struct Metadata {
    version: String,
    kani_version: String,
    target: String,
}

#[derive(Deserialize)]
struct Tools {
    kani: String,
    rustc: String,
    cbmc: String,
    goto_cc: String,
    goto_instrument: String,
    solvers: Vec<Solver>,
}

#[derive(Deserialize)]
struct Solver {
    name: String,
}

#[derive(Deserialize)]
struct Harness {
    pretty_name: String,
    source: Source,
    attributes: Attributes,
    has_loop_contracts: bool,
    is_automatically_generated: bool,
}

#[derive(Deserialize)]
struct Attributes {
    kind: String,
    should_panic: bool,
}

#[derive(Deserialize)]
struct Verification {
    summary: Summary,
    results: Vec<HarnessResult>,
}

#[derive(Deserialize)]
struct Summary {
    total_harnesses: usize,
    executed: usize,
    status: String,
    successful: usize,
    failed: usize,
}

#[derive(Deserialize)]
struct HarnessResult {
    harness_id: String,
    status: String,
    checks: Vec<Check>,
}

#[derive(Deserialize)]
struct Source {
    file: String,
}

#[derive(Deserialize)]
struct Check {
    function: String,
    location: Source,
    status: String,
    description: String,
    category: String,
}

pub(super) fn qualify(bytes: &[u8], expected: &[&str]) -> Result<(), String> {
    let export: Export =
        serde_json::from_slice(bytes).map_err(|error| format!("invalid Kani export: {error}"))?;
    if export.metadata.version != "1.0"
        || export.metadata.kani_version != PINS.kani_verifier
        || export.tools.kani != PINS.kani_verifier
        || Some(export.metadata.target.as_str())
            != acacia_dev_support::cargo_target::current_host_triple()
        || export.tools.rustc != super::RUSTC_VERSION
        || export.tools.cbmc
            != format!(
                "{} (cbmc-{})",
                acacia_dev_support::kani_setup::CBMC_VERSION,
                acacia_dev_support::kani_setup::CBMC_VERSION
            )
        || export.tools.goto_instrument != export.tools.cbmc
        || [
            &export.tools.rustc,
            &export.tools.cbmc,
            &export.tools.goto_cc,
            &export.tools.goto_instrument,
        ]
        .iter()
        .any(|version| version.is_empty())
        || export.tools.solvers.len() != 1
        || export.tools.solvers[0].name != "cadical"
    {
        return Err("Kani export has missing or unexpected toolchain provenance".into());
    }
    let required: BTreeSet<_> = expected.iter().copied().collect();
    if required.is_empty() || required.len() != expected.len() {
        return Err("proof selection must be nonempty and unique".into());
    }
    let selected: BTreeSet<_> = export
        .harness_metadata
        .iter()
        .map(|h| h.pretty_name.as_str())
        .collect();
    let executed: BTreeSet<_> = export
        .verification_results
        .results
        .iter()
        .map(|r| r.harness_id.as_str())
        .collect();
    let summary = &export.verification_results.summary;
    if selected != required
        || executed != required
        || export.harness_metadata.len() != required.len()
        || export.verification_results.results.len() != required.len()
        || summary.total_harnesses != required.len()
        || summary.executed != required.len()
        || summary.successful != required.len()
        || summary.failed != 0
        || summary.status != "completed"
    {
        return Err("Kani did not successfully execute the exact required harness set".into());
    }
    for harness in &export.harness_metadata {
        if harness.attributes.kind != "Proof"
            || harness.attributes.should_panic
            || harness.has_loop_contracts
            || harness.is_automatically_generated
        {
            return Err(format!(
                "unsupported proof contract: {}",
                harness.pretty_name
            ));
        }
    }
    for result in &export.verification_results.results {
        let harness = export
            .harness_metadata
            .iter()
            .find(|h| h.pretty_name == result.harness_id)
            .ok_or("missing harness metadata")?;
        let local = |check: &Check| {
            check.function == result.harness_id && check.location.file == harness.source.file
        };
        let assertion = result.checks.iter().any(|check| {
            local(check)
                && check.category == "assertion"
                && check.status == "Success"
                && check.description.starts_with("assertion failed:")
        });
        let reachable = result.checks.iter().any(|check| {
            local(check)
                && check.category == "cover"
                && check.description == "proof input is reachable"
                && check.status == "Satisfied"
        });
        if result.status != "Success"
            || !assertion
            || !reachable
            || result.checks.iter().any(|check| {
                !matches!(
                    check.status.as_str(),
                    "Success" | "Unreachable" | "Satisfied"
                )
            })
        {
            return Err(format!(
                "proof failed, incomplete, or vacuous: {}",
                result.harness_id
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/kani/export/mod.rs"]
mod tests;
