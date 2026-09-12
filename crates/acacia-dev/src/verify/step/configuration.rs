use super::super::{
    artifact::validate_artifact_declarations,
    capability::RequiredCapabilityKind,
    evidence::{current_host_triple, StepId},
};
use super::{Step, StepResource};

pub(super) fn error(step: &Step) -> Option<String> {
    let cargo_hack = step.program == "cargo" && step.args.first() == Some(&"hack");
    if cargo_hack != step.disposable_source {
        return Some("cargo-hack requires a dedicated disposable source snapshot".to_owned());
    }
    if cargo_hack && (!step.args.contains(&"--no-dev-deps") || step.args.get(1) != Some(&"check")) {
        return Some("disposable cargo-hack steps must check without dev-dependencies".to_owned());
    }
    if cargo_hack
        && !step
            .exclusive_resources
            .contains(&StepResource::FeatureCoverage)
    {
        return Some(
            "cargo-hack target cache requires the exclusive feature-coverage resource".to_owned(),
        );
    }
    if !step.id.is_valid() {
        return Some(format!(
            "invalid step ID {:?}; expected lowercase machine-safe text",
            step.id.as_str()
        ));
    }
    if let Err(reason) = validate_artifact_declarations(
        &step.produced_artifacts,
        &step.evidence_artifacts,
        &step.required_artifacts,
    ) {
        return Some(format!("invalid workspace artifact declarations: {reason}"));
    }
    for (index, dependency) in step.dependencies.iter().copied().enumerate() {
        let dependency_id = StepId::new(dependency);
        if !dependency_id.is_valid() {
            return Some(format!(
                "invalid dependency step ID {dependency:?}; expected lowercase machine-safe text"
            ));
        }
        if dependency == step.id.as_str() {
            return Some("a verifier step cannot depend on itself".to_string());
        }
        if step.dependencies[..index].contains(&dependency) {
            return Some(format!(
                "dependency `{dependency}` is declared more than once"
            ));
        }
    }
    for (index, resource) in step.exclusive_resources.iter().copied().enumerate() {
        if step.exclusive_resources[..index].contains(&resource) {
            return Some(format!(
                "exclusive resource `{}` is declared more than once",
                resource.name()
            ));
        }
    }
    for (index, key) in step.removed_env.iter().copied().enumerate() {
        if key.trim().is_empty() {
            return Some("removed environment variable name must not be empty".to_owned());
        }
        if step.removed_env[..index].contains(&key) {
            return Some(format!(
                "environment variable `{key}` is removed more than once"
            ));
        }
        if step.env.iter().any(|(candidate, _)| *candidate == key)
            || step
                .workspace_env
                .iter()
                .any(|(candidate, _)| *candidate == key)
        {
            return Some(format!(
                "environment variable `{key}` is both removed and assigned"
            ));
        }
    }
    if step
        .evidence_policy
        .required_capability()
        .is_some_and(RequiredCapabilityKind::uses_gpu_device)
    {
        let capability = step
            .evidence_policy
            .required_capability()
            .expect("GPU-backed capability was matched");
        if !step.env.contains(&("ACACIA_REQUIRE_GPU", "1")) {
            return Some(format!(
                "{} evidence requires ACACIA_REQUIRE_GPU=1 so unavailability fails",
                capability.as_str()
            ));
        }
        let adapters = step
            .env
            .iter()
            .filter(|(key, _)| *key == "ACACIA_GPU_TEST_ADAPTER")
            .map(|(_, value)| *value)
            .collect::<Vec<_>>();
        if !matches!(adapters.as_slice(), ["hardware"] | ["software"]) {
            return Some(format!(
                "{} evidence requires one ACACIA_GPU_TEST_ADAPTER=hardware or software; found \
                 {adapters:?}",
                capability.as_str()
            ));
        }
    }
    if step.evidence_policy.is_libtest() {
        let Some(expected_target) = current_host_triple() else {
            return Some(
                "exact libtest evidence is unsupported on this unmodeled build host".to_string(),
            );
        };
        let declared = step
            .env
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("CARGO_BUILD_TARGET"))
            .map(|(_, value)| *value)
            .collect::<Vec<_>>();
        let workspace_declarations = step
            .workspace_env
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("CARGO_BUILD_TARGET"))
            .count();
        if declared.as_slice() != [expected_target] || workspace_declarations != 0 {
            return Some(format!(
                "exact libtest evidence requires one CARGO_BUILD_TARGET={expected_target}; found env {declared:?} and {workspace_declarations} workspace declarations"
            ));
        }
    }
    if step.evidence_policy.is_dotnet_test() {
        let declared = step
            .env
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("DOTNET_CLI_UI_LANGUAGE"))
            .map(|(_, value)| *value)
            .collect::<Vec<_>>();
        let workspace_declarations = step
            .workspace_env
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("DOTNET_CLI_UI_LANGUAGE"))
            .count();
        if declared.as_slice() != ["en-US"] || workspace_declarations != 0 {
            return Some(format!(
                "dotnet test evidence requires one DOTNET_CLI_UI_LANGUAGE=en-US; found env {declared:?} and {workspace_declarations} workspace declarations"
            ));
        }
    }
    let required_artifacts = step
        .required_artifacts
        .iter()
        .map(|artifact| artifact.path)
        .collect::<Vec<_>>();
    let evidence_artifacts = step
        .evidence_artifacts
        .iter()
        .map(|artifact| artifact.path)
        .collect::<Vec<_>>();
    if let Some(reason) = step
        .evidence_policy
        .evidence_artifact_path_error(&evidence_artifacts)
    {
        return Some(format!("invalid evidence policy: {reason}"));
    }
    if let Some(reason) = step
        .evidence_policy
        .artifact_required_path_error(&required_artifacts)
    {
        return Some(format!("invalid evidence policy: {reason}"));
    }
    step.evidence_policy
        .configuration_error(
            step.program,
            &step.args,
            step.produced_artifacts.len(),
            step.required_artifacts.len(),
        )
        .map(|reason| format!("invalid evidence policy: {reason}"))
}
