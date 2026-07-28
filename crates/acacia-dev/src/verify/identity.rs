use std::{fmt::Write as FmtWrite, path::Path};

use sha2::{Digest, Sha256};

const VERIFIER_SOURCES: &[(&str, &str)] = &[
    (
        ".cargo/config.toml",
        include_str!("../../../../.cargo/config.toml"),
    ),
    ("Cargo.lock", include_str!("../../../../Cargo.lock")),
    ("Cargo.toml", include_str!("../../../../Cargo.toml")),
    (
        "crates/acacia-dev/Cargo.toml",
        include_str!("../../Cargo.toml"),
    ),
    (
        "crates/acacia-validation/Cargo.toml",
        include_str!("../../../acacia-validation/Cargo.toml"),
    ),
    (
        "crates/acacia-validation/src/assessment.rs",
        include_str!("../../../acacia-validation/src/assessment.rs"),
    ),
    (
        "crates/acacia-validation/src/bin/validation.rs",
        include_str!("../../../acacia-validation/src/bin/validation.rs"),
    ),
    (
        "crates/acacia-validation/src/bin/validation_cli.rs",
        include_str!("../../../acacia-validation/src/bin/validation_cli.rs"),
    ),
    (
        "crates/acacia-validation/src/bin/validation_cli/commands.rs",
        include_str!("../../../acacia-validation/src/bin/validation_cli/commands.rs"),
    ),
    (
        "crates/acacia-validation/src/bin/validation_cli/parse.rs",
        include_str!("../../../acacia-validation/src/bin/validation_cli/parse.rs"),
    ),
    (
        "crates/acacia-validation/src/catalog.rs",
        include_str!("../../../acacia-validation/src/catalog.rs"),
    ),
    (
        "crates/acacia-validation/src/catalog_digest.rs",
        include_str!("../../../acacia-validation/src/catalog_digest.rs"),
    ),
    (
        "crates/acacia-validation/src/completeness.rs",
        include_str!("../../../acacia-validation/src/completeness.rs"),
    ),
    (
        "crates/acacia-validation/src/completeness/diagnose.rs",
        include_str!("../../../acacia-validation/src/completeness/diagnose.rs"),
    ),
    (
        "crates/acacia-validation/src/completeness/inventory.rs",
        include_str!("../../../acacia-validation/src/completeness/inventory.rs"),
    ),
    (
        "crates/acacia-validation/src/domain_shard.rs",
        include_str!("../../../acacia-validation/src/domain_shard.rs"),
    ),
    (
        "crates/acacia-validation/src/evidence.rs",
        include_str!("../../../acacia-validation/src/evidence.rs"),
    ),
    (
        "crates/acacia-validation/src/evidence_bundle.rs",
        include_str!("../../../acacia-validation/src/evidence_bundle.rs"),
    ),
    (
        "crates/acacia-validation/src/evidence_digest.rs",
        include_str!("../../../acacia-validation/src/evidence_digest.rs"),
    ),
    (
        "crates/acacia-validation/src/evidence_error.rs",
        include_str!("../../../acacia-validation/src/evidence_error.rs"),
    ),
    (
        "crates/acacia-validation/src/evidence_target.rs",
        include_str!("../../../acacia-validation/src/evidence_target.rs"),
    ),
    (
        "crates/acacia-validation/src/evidence_validation.rs",
        include_str!("../../../acacia-validation/src/evidence_validation.rs"),
    ),
    (
        "crates/acacia-validation/src/id.rs",
        include_str!("../../../acacia-validation/src/id.rs"),
    ),
    (
        "crates/acacia-validation/src/lib.rs",
        include_str!("../../../acacia-validation/src/lib.rs"),
    ),
    (
        "crates/acacia-validation/src/model.rs",
        include_str!("../../../acacia-validation/src/model.rs"),
    ),
    (
        "crates/acacia-validation/src/mutation.rs",
        include_str!("../../../acacia-validation/src/mutation.rs"),
    ),
    (
        "crates/acacia-validation/src/projection.rs",
        include_str!("../../../acacia-validation/src/projection.rs"),
    ),
    (
        "crates/acacia-validation/src/projection/error.rs",
        include_str!("../../../acacia-validation/src/projection/error.rs"),
    ),
    (
        "crates/acacia-validation/src/provenance.rs",
        include_str!("../../../acacia-validation/src/provenance.rs"),
    ),
    (
        "crates/acacia-validation/src/seed.rs",
        include_str!("../../../acacia-validation/src/seed.rs"),
    ),
    (
        "crates/acacia-validation/src/specification.rs",
        include_str!("../../../acacia-validation/src/specification.rs"),
    ),
    (
        "crates/acacia-validation/src/specification/markdown.rs",
        include_str!("../../../acacia-validation/src/specification/markdown.rs"),
    ),
    (
        "crates/acacia-validation/src/specification/triage.rs",
        include_str!("../../../acacia-validation/src/specification/triage.rs"),
    ),
    (
        "crates/acacia-dev/src/actions.rs",
        include_str!("../actions.rs"),
    ),
    (
        "crates/acacia-dev/src/actions/catalog.rs",
        include_str!("../actions/catalog.rs"),
    ),
    (
        "crates/acacia-dev/src/actions/catalog/first.rs",
        include_str!("../actions/catalog/first.rs"),
    ),
    (
        "crates/acacia-dev/src/actions/catalog/second.rs",
        include_str!("../actions/catalog/second.rs"),
    ),
    (
        "crates/acacia-dev/src/formal.rs",
        include_str!("../formal.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/artifacts.rs",
        include_str!("../formal/artifacts.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/bindings.rs",
        include_str!("../formal/bindings.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/catalog.rs",
        include_str!("../formal/catalog.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/inventory.rs",
        include_str!("../formal/inventory.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/inventory/coverage.rs",
        include_str!("../formal/inventory/coverage.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/inventory/evidence.rs",
        include_str!("../formal/inventory/evidence.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/inventory/exclusions.rs",
        include_str!("../formal/inventory/exclusions.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/inventory/reachability.rs",
        include_str!("../formal/inventory/reachability.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/materialize.rs",
        include_str!("../formal/materialize.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/projection.rs",
        include_str!("../formal/projection.rs"),
    ),
    (
        "crates/acacia-dev/src/formal/registry/action_bindings.tsv",
        include_str!("../formal/registry/action_bindings.tsv"),
    ),
    (
        "crates/acacia-dev/src/formal/registry/catalog_evidence.tsv",
        include_str!("../formal/registry/catalog_evidence.tsv"),
    ),
    (
        "crates/acacia-dev/src/formal/registry/step_bindings.tsv",
        include_str!("../formal/registry/step_bindings.tsv"),
    ),
    ("crates/acacia-dev/src/main.rs", include_str!("../main.rs")),
    (
        "crates/acacia-dev/src/process_helpers.rs",
        include_str!("../process_helpers.rs"),
    ),
    (
        "crates/acacia-dev/src/ui_session.rs",
        include_str!("../ui_session.rs"),
    ),
    (
        "crates/acacia-dev/src/verify.rs",
        include_str!("../verify.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/artifact.rs",
        include_str!("artifact.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/cache.rs",
        include_str!("cache.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence.rs",
        include_str!("evidence.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/configuration.rs",
        include_str!("evidence/configuration.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/configuration/selection.rs",
        include_str!("evidence/configuration/selection.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/configuration/selection/command.rs",
        include_str!("evidence/configuration/selection/command.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/configuration/selection/target_inventory.rs",
        include_str!("evidence/configuration/selection/target_inventory.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/configuration/selection/target_inventory/coverage_batches.rs",
        include_str!(
            "evidence/configuration/selection/target_inventory/coverage_batches.rs"
        ),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/configuration/selection/target_inventory/coverage_batches.tsv",
        include_str!(
            "evidence/configuration/selection/target_inventory/coverage_batches.tsv"
        ),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/configuration/selection/target_inventory/deferred_targets.tsv",
        include_str!(
            "evidence/configuration/selection/target_inventory/deferred_targets.tsv"
        ),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/configuration/selection/target_inventory/model.rs",
        include_str!("evidence/configuration/selection/target_inventory/model.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/configuration/selection/target_inventory/model/feature_gate.rs",
        include_str!(
            "evidence/configuration/selection/target_inventory/model/feature_gate.rs"
        ),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/configuration/selection/target_inventory/omissions.rs",
        include_str!("evidence/configuration/selection/target_inventory/omissions.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/dotnet.rs",
        include_str!("evidence/dotnet.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/dotnet/configuration.rs",
        include_str!("evidence/dotnet/configuration.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/dotnet/trx.rs",
        include_str!("evidence/dotnet/trx.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/dotnet_contract.rs",
        include_str!("evidence/dotnet_contract.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/inventory.rs",
        include_str!("evidence/inventory.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/libtest.rs",
        include_str!("evidence/libtest.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/evidence/libtest_contract.rs",
        include_str!("evidence/libtest_contract.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/identity.rs",
        include_str!("identity.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/initialization.rs",
        include_str!("initialization.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/inputs.rs",
        include_str!("inputs.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/options.rs",
        include_str!("options.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/prewarm.rs",
        include_str!("prewarm.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/process.rs",
        include_str!("process.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/process_unix.rs",
        include_str!("process_unix.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/report.rs",
        include_str!("report.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/run_lock.rs",
        include_str!("run_lock.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/runner.rs",
        include_str!("runner.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/runner/cache_identity.rs",
        include_str!("runner/cache_identity.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/runner/catalog.rs",
        include_str!("runner/catalog.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/runner/presentation.rs",
        include_str!("runner/presentation.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/step.rs",
        include_str!("step.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/step/environment.rs",
        include_str!("step/environment.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/step/review.rs",
        include_str!("step/review.rs"),
    ),
    (
        "crates/acacia-dev/src/verify/step_support.rs",
        include_str!("step_support.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps.rs",
        include_str!("../verify_steps.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps/baseline.rs",
        include_str!("../verify_steps/baseline.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps/coreclr.rs",
        include_str!("../verify_steps/coreclr.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps/editor.rs",
        include_str!("../verify_steps/editor.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps/gpu_inventory.rs",
        include_str!("../verify_steps/gpu_inventory.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps/isolation.rs",
        include_str!("../verify_steps/isolation.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps/managed_tests.rs",
        include_str!("../verify_steps/managed_tests.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps/package_tests.rs",
        include_str!("../verify_steps/package_tests.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps/platform.rs",
        include_str!("../verify_steps/platform.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps/quality.rs",
        include_str!("../verify_steps/quality.rs"),
    ),
    (
        "crates/acacia-dev/src/verify_steps/release.rs",
        include_str!("../verify_steps/release.rs"),
    ),
    (
        "crates/acacia-dev/src/warnings.rs",
        include_str!("../warnings.rs"),
    ),
];

pub(crate) fn verifier_source_identity_error(root: &Path) -> Option<String> {
    let disk_sources = match disk_sources(root) {
        Ok(sources) => sources,
        Err(reason) => return Some(reason),
    };
    let compiled = compiled_verifier_identity();
    let current = framed_identity(
        disk_sources
            .iter()
            .map(|(path, source)| (path.as_str(), source.as_slice())),
    );
    if compiled == current {
        return None;
    }

    let differing = VERIFIER_SOURCES
        .iter()
        .zip(&disk_sources)
        .filter_map(|((path, compiled), (_, current))| {
            (compiled.as_bytes() != current.as_slice()).then_some(*path)
        })
        .collect::<Vec<_>>();
    Some(format!(
        "running verifier was compiled from different source bytes (compiled={compiled}, current={current}, differing={differing:?}); rebuild and rerun from a stable tree"
    ))
}

pub(crate) fn compiled_verifier_identity() -> String {
    framed_identity(
        VERIFIER_SOURCES
            .iter()
            .map(|(path, source)| (*path, source.as_bytes())),
    )
}

fn disk_sources(root: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    VERIFIER_SOURCES
        .iter()
        .map(|(relative, _)| {
            let path = root.join(relative);
            std::fs::read(&path)
                .map(|bytes| ((*relative).to_string(), bytes))
                .map_err(|error| {
                    format!(
                        "read verifier implementation source {}: {error}",
                        path.display()
                    )
                })
        })
        .collect()
}

fn framed_identity<'a>(sources: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> String {
    let mut hasher = Sha256::new();
    update_field(&mut hasher, b"acacia-verifier-source-identity-v1");
    for (path, source) in sources {
        update_field(&mut hasher, path.as_bytes());
        update_field(&mut hasher, source);
    }
    let mut encoded = String::with_capacity(64);
    for byte in hasher.finalize() {
        write!(&mut encoded, "{byte:02x}").expect("writing to a String cannot fail");
    }
    encoded
}

fn update_field(hasher: &mut Sha256, value: &[u8]) {
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value);
}

#[cfg(test)]
pub(crate) fn compiled_verifier_sources() -> Vec<(std::path::PathBuf, &'static [u8])> {
    VERIFIER_SOURCES
        .iter()
        .map(|(path, source)| (std::path::PathBuf::from(path), source.as_bytes()))
        .collect()
}

#[cfg(test)]
pub(crate) fn identity_for_test(sources: &[(&str, &[u8])]) -> String {
    framed_identity(sources.iter().copied())
}
