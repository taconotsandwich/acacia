#[test]
fn artifact_inspection_is_bound_to_a_supported_exact_oracle() {
    let inspection = Step::command(
        "test.artifact-inspection",
        "artifact inspection",
        "grep",
        vec!["-q", "-a", "required-export", "target/module.wasm"],
    )
    .with_artifact_evidence()
    .requiring_workspace_artifact("target/module.wasm");
    assert!(inspection.configuration_error().is_none());

    let text_inspection = Step::command(
        "test.text-artifact-inspection",
        "text artifact inspection",
        "grep",
        vec!["-q", "^status=ok$", "target/receipt.txt"],
    )
    .with_artifact_evidence()
    .requiring_workspace_artifact("target/receipt.txt");
    assert!(text_inspection.configuration_error().is_none());

    let mut substituted_program = inspection.clone();
    substituted_program.program = "true";
    substituted_program.args.clear();
    assert!(
        substituted_program.configuration_error().is_some(),
        "a no-op program must not impersonate the bound artifact oracle"
    );

    let mut substituted_query = inspection.clone();
    substituted_query.args[2] = "unrelated-export";
    assert!(
        substituted_query.configuration_error().is_some(),
        "changing only the inspection query must invalidate the bound oracle"
    );

    let unsupported = Step::command("test.no-op-inspection", "no-op inspection", "true", vec![])
        .with_artifact_evidence()
        .requiring_workspace_artifact("target/module.wasm");
    assert!(
        unsupported.configuration_error().is_some(),
        "an unsupported program must not declare itself as an artifact inspection"
    );

    let wrong_file = Step::command(
        "test.wrong-file-inspection",
        "wrong file inspection",
        "grep",
        vec!["-q", "-a", "required-export", "target/other.wasm"],
    )
    .with_artifact_evidence()
    .requiring_workspace_artifact("target/module.wasm");
    assert!(
        wrong_file.configuration_error().is_some(),
        "a bound grep oracle must inspect its declared required artifact"
    );

    let path_as_query = Step::command(
        "test.path-as-query-inspection",
        "path as query inspection",
        "grep",
        vec!["-q", "-a", "target/module.wasm", "target/other.wasm"],
    )
    .with_artifact_evidence()
    .requiring_workspace_artifact("target/module.wasm");
    assert!(
        path_as_query.configuration_error().is_some(),
        "a required artifact used as the grep query is not the inspected file"
    );

    let omitted_input = Step::command(
        "test.omitted-input-inspection",
        "omitted input inspection",
        "dotnet",
        vec![
            "run",
            "--project",
            "Verifier.csproj",
            "--",
            "target/first.dll",
        ],
    )
    .with_artifact_evidence()
    .requiring_workspace_artifact("target/first.dll")
    .requiring_workspace_artifact("target/second.dll");
    assert!(
        omitted_input.configuration_error().is_some(),
        "an inspection runner must reference every declared input artifact"
    );

    let duplicate_input = inspection
        .clone()
        .requiring_workspace_artifact("target/module.wasm");
    assert!(
        duplicate_input.configuration_error().is_some(),
        "duplicating one declared input must not inflate artifact evidence"
    );

    let generated = Step::command(
        "test.generated-artifact",
        "generated artifact",
        "cargo",
        vec!["run", "-p", "fixture-generator", "--", "generate"],
    )
    .with_artifact_evidence()
    .producing_workspace_executable("target/generated-worker");
    assert!(
        generated.configuration_error().is_none(),
        "an exact Cargo runner may qualify its declared generated artifact"
    );

    let no_artifact = Step::command(
        "test.unbound-generator",
        "unbound generator",
        "cargo",
        vec!["run", "-p", "fixture-generator", "--", "generate"],
    )
    .with_artifact_evidence();
    assert!(
        no_artifact.configuration_error().is_some(),
        "a Cargo runner without a declared produced or input artifact must not qualify"
    );
}

#[test]
fn every_dotnet_step_binds_one_unique_trx_artifact_to_its_policy() {
    let mut paths = std::collections::BTreeSet::new();
    let mut count = 0;
    for step in all_steps() {
        let EvidencePolicy::DotnetTestTarget(target) = &step.evidence_policy else {
            continue;
        };
        count += 1;
        assert_eq!(
            step.evidence_artifacts.len(),
            1,
            "{} must declare exactly one evidence artifact",
            step.id.as_str()
        );
        assert_eq!(
            step.evidence_artifacts[0].path,
            target.command.trx.path,
            "{} detached its TRX path from the evidence policy",
            step.id.as_str()
        );
        assert!(
            paths.insert(target.command.trx.path),
            "{} reuses TRX path `{}`",
            step.id.as_str(),
            target.command.trx.path
        );

        let mut missing = step.clone();
        missing.evidence_artifacts.clear();
        assert!(
            missing.configuration_error().is_some(),
            "{} accepted a missing TRX artifact binding",
            step.id.as_str()
        );

        let extra = step.clone().producing_workspace_evidence(
            "target/acacia-dev/dotnet-test-results/unbound/results.trx",
        );
        assert!(
            extra.configuration_error().is_some(),
            "{} accepted an extra TRX artifact binding",
            step.id.as_str()
        );

        let mut substituted = step.clone();
        substituted.evidence_artifacts[0].path =
            "target/acacia-dev/dotnet-test-results/substituted/results.trx";
        assert!(
            substituted.configuration_error().is_some(),
            "{} accepted a substituted TRX artifact path",
            step.id.as_str()
        );
    }
    assert_eq!(count, 4, "managed dotnet step inventory changed");
}

#[test]
fn acceptance_step_binds_only_its_canonical_ndjson_evidence_path() {
    let step = acceptance_steps()
        .into_iter()
        .find(|step| step.id.as_str() == "acceptance.automated-headless-scenarios")
        .unwrap();
    let EvidencePolicy::AcceptanceArtifact(artifact) = &step.evidence_policy else {
        panic!("acceptance runner must use canonical acceptance evidence");
    };
    assert_eq!(step.evidence_artifacts.len(), 1);
    assert_eq!(step.evidence_artifacts[0].path, artifact.path);

    let mut missing = step.clone();
    missing.evidence_artifacts.clear();
    assert!(missing.configuration_error().is_some());

    let extra = step
        .clone()
        .producing_workspace_evidence("target/acacia-dev/evidence/unbound.ndjson");
    assert!(extra.configuration_error().is_some());

    let mut substituted = step;
    substituted.evidence_artifacts[0].path = "target/acacia-dev/evidence/substituted.ndjson";
    assert!(substituted.configuration_error().is_some());
}

#[test]
fn artifact_declarations_require_canonical_workspace_relative_paths() {
    for (path, expected) in [
        ("", "nonempty"),
        (".", "canonical"),
        ("./target/output.bin", "canonical"),
        ("target/./output.bin", "canonical"),
        ("target//output.bin", "canonical"),
        ("target/output.bin/", "canonical"),
        ("target\\output.bin", "canonical"),
        ("../target/output.bin", "must stay beneath the workspace"),
        ("/target/output.bin", "must stay beneath the workspace"),
    ] {
        let error = test_step("invalid artifact path", "true", vec![])
            .producing_workspace_artifact(path)
            .configuration_error()
            .expect("a noncanonical artifact declaration must fail configuration");
        assert!(
            error.contains("invalid workspace artifact declarations"),
            "{path:?}: {error}"
        );
        assert!(error.contains(expected), "{path:?}: {error}");
    }
}

#[test]
fn artifact_paths_are_unique_within_each_role() {
    let path = "target/acacia-dev/duplicate.bin";
    for (role, step) in [
        (
            "produced",
            test_step("duplicate produced", "true", vec![])
                .producing_workspace_artifact(path)
                .producing_workspace_artifact(path),
        ),
        (
            "evidence",
            test_step("duplicate evidence", "true", vec![])
                .producing_workspace_evidence(path)
                .producing_workspace_evidence(path),
        ),
        (
            "required",
            test_step("duplicate required", "true", vec![])
                .requiring_workspace_artifact(path)
                .requiring_workspace_artifact(path),
        ),
    ] {
        let error = step
            .configuration_error()
            .expect("duplicate artifact declarations must fail configuration");
        assert!(
            error.contains(&format!("duplicate {role} artifact path")),
            "{error}"
        );
    }

    let error = test_step("case-aliased outputs", "true", vec![])
        .producing_workspace_artifact("target/acacia-dev/output.bin")
        .producing_workspace_artifact("target/acacia-dev/OUTPUT.bin")
        .configuration_error()
        .expect("case aliases must not become one physical output on macOS");
    assert!(
        error.contains("duplicate produced artifact paths"),
        "{error}"
    );
}

#[test]
fn artifact_paths_are_disjoint_across_roles() {
    let path = "target/acacia-dev/overlap.bin";
    for (roles, step) in [
        (
            "produced and evidence",
            test_step("produced evidence overlap", "true", vec![])
                .producing_workspace_artifact(path)
                .producing_workspace_evidence(path),
        ),
        (
            "produced and required",
            test_step("produced required overlap", "true", vec![])
                .producing_workspace_artifact(path)
                .requiring_workspace_artifact(path),
        ),
        (
            "evidence and required",
            test_step("evidence required overlap", "true", vec![])
                .producing_workspace_evidence(path)
                .requiring_workspace_artifact(path),
        ),
    ] {
        let error = step
            .configuration_error()
            .expect("cross-role artifact declarations must fail configuration");
        assert!(
            error.contains(&format!("declared as both {roles}")),
            "{error}"
        );
    }

    let error = test_step("case-aliased roles", "true", vec![])
        .producing_workspace_artifact("target/acacia-dev/output.bin")
        .requiring_workspace_artifact("target/acacia-dev/OUTPUT.bin")
        .configuration_error()
        .expect("case aliases must not overlap roles on case-insensitive filesystems");
    assert!(error.contains("same portable workspace path"), "{error}");
    assert!(error.contains("both produced and required"), "{error}");
}

#[cfg(unix)]
#[test]
fn zero_byte_produced_artifact_cannot_qualify_a_successful_process() {
    let temp = tempfile::tempdir().unwrap();
    let step = test_step(
        "empty output",
        "sh",
        vec!["-c", "mkdir -p target; : > target/output.bin"],
    )
    .producing_workspace_artifact("target/output.bin");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();
    let StepOutcome::Failed(message) = report.outcome else {
        panic!("an empty output from a successful producer must fail");
    };
    assert!(message.contains("is empty"), "{message}");
}

#[cfg(unix)]
#[test]
fn zero_byte_evidence_cannot_qualify_a_successful_process() {
    use std::os::unix::fs::PermissionsExt;

    const TRX_DIRECTORY: &str = "target/acacia-dev/dotnet-test-results/empty-evidence";
    const TRX_PATH: &str = "target/acacia-dev/dotnet-test-results/empty-evidence/results.trx";
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(temp.path().join(TRX_DIRECTORY)).unwrap();
    let bin = temp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let fake_dotnet = bin.join("dotnet");
    std::fs::write(
        &fake_dotnet,
        b"#!/bin/sh\n: > target/acacia-dev/dotnet-test-results/empty-evidence/results.trx\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake_dotnet, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path: &'static str = Box::leak(bin.to_str().unwrap().to_owned().into_boxed_str());
    let command = DotnetTestCommand::new(
        "Tests.csproj",
        None,
        None,
        Vec::new(),
        DotnetTrxArtifact::new(TRX_DIRECTORY, TRX_PATH),
    );
    let step = Step::command(
        "test.empty-trx-evidence",
        "empty TRX evidence",
        "dotnet",
        command.args(),
    )
    .with_evidence(EvidencePolicy::dotnet_test(command))
    .producing_workspace_evidence(TRX_PATH)
    .with_env("DOTNET_CLI_UI_LANGUAGE", "en-US")
    .with_env("PATH", path);

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();
    let StepOutcome::Failed(message) = report.outcome else {
        panic!("empty evidence from a successful producer must fail");
    };
    assert!(message.contains("is empty"), "{message}");
}

#[test]
fn empty_required_file_remains_a_valid_input() {
    let temp = tempfile::tempdir().unwrap();
    let artifact = temp.path().join("target/empty-input");
    std::fs::create_dir_all(artifact.parent().unwrap()).unwrap();
    std::fs::write(&artifact, b"").unwrap();
    let step = test_step("empty required input", "true", vec![])
        .requiring_workspace_artifact("target/empty-input");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: Duration::from_secs(5),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();
    assert_eq!(report.outcome, StepOutcome::Passed);
}
