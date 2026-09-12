use std::time::Duration;

use crate::verify::{EvidencePolicy, HostPlatform, Step};

pub(crate) const FORMAL_CATALOG_ARTIFACT: &str = "target/acacia-dev/formal/validation-catalog.json";
pub(crate) const FORMAL_INVENTORY_ARTIFACT: &str =
    "target/acacia-dev/formal/completeness-inventory.json";

pub(crate) fn formal_reachability_steps() -> Vec<Step> {
    let mut steps = [
        (
            "formal.reachability.ecs-schedule",
            "compile the reviewed ECS phase executor benchmark configuration",
            vec!["check", "-p", "acacia-ecs", "--bench", "schedule_bench"],
        ),
        (
            "formal.reachability.ecs-transform-scale",
            "compile the reviewed ECS transform benchmark configuration",
            vec![
                "check",
                "-p",
                "acacia-ecs",
                "--bench",
                "transform_scale",
                "--features",
                "dimension-2d,dimension-3d",
            ],
        ),
        (
            "formal.reachability.loader-eviction",
            "compile the reviewed loader eviction benchmark configuration",
            vec![
                "check",
                "--locked",
                "-p",
                "acacia-loader",
                "--bench",
                "eviction",
                "--no-default-features",
                "--features",
                "std",
            ],
        ),
        (
            "formal.reachability.loader-eviction-allocations",
            "compile the reviewed loader allocation benchmark configuration",
            vec![
                "check",
                "--locked",
                "-p",
                "acacia-loader",
                "--bench",
                "eviction_allocations",
                "--no-default-features",
                "--features",
                "std",
            ],
        ),
        (
            "formal.reachability.net-authority-validation",
            "compile the reviewed network authority validation benchmark configuration",
            vec![
                "check",
                "-p",
                "acacia-net",
                "--bench",
                "authority_validation",
                "--features",
                "authority",
            ],
        ),
        (
            "formal.reachability.net-replication-delta-dense",
            "compile the reviewed dense replication delta benchmark configuration",
            vec![
                "check",
                "-p",
                "acacia-net",
                "--bench",
                "replication_delta_dense",
                "--features",
                "replication",
            ],
        ),
        (
            "formal.reachability.net-replication-sparse",
            "compile the reviewed sparse replication benchmark configuration",
            vec![
                "check",
                "-p",
                "acacia-net",
                "--bench",
                "replication_sparse",
                "--features",
                "replication",
            ],
        ),
        (
            "formal.reachability.net-smoke-example",
            "compile the reviewed insecure network example configuration",
            vec![
                "check",
                "-p",
                "acacia-net",
                "--example",
                "smoke",
                "--features",
                "insecure-skip-verify",
            ],
        ),
        (
            "formal.reachability.scripting-command-queue",
            "compile the reviewed managed script command benchmark configuration",
            vec![
                "check",
                "-p",
                "acacia-scripting-core",
                "--bench",
                "script_command_queue",
                "--features",
                "dimension-2d,dimension-3d,managed",
            ],
        ),
        (
            "formal.reachability.terrain-hot-paths",
            "compile the reviewed terrain authoring benchmark configuration",
            vec![
                "check",
                "-p",
                "acacia-terrain",
                "--bench",
                "terrain_hot_paths",
                "--no-default-features",
                "--features",
                "authoring",
            ],
        ),
        (
            "formal.reachability.tilemap-collision-regeneration",
            "compile the reviewed tilemap collision benchmark configuration",
            vec![
                "check",
                "-p",
                "acacia-tilemap",
                "--bench",
                "collision_regeneration",
                "--no-default-features",
                "--features",
                "physics-2d",
            ],
        ),
    ]
    .into_iter()
    .map(|(id, name, args)| {
        Step::command(id, name, "cargo", args).with_evidence(EvidencePolicy::CompileOnly)
    })
    .collect::<Vec<_>>();
    steps.push(
        Step::command(
            "formal.reachability.boot-linkcheck-bare",
            "compile the reviewed bare boot linkcheck entry configuration",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-boot-linkcheck",
                "--bin",
                "acacia-runtime-linkcheck",
                "--features",
                "bare",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly),
    );
    steps.push(
        Step::command(
            "formal.reachability.boot-linkcheck-qemu",
            "compile the reviewed QEMU boot entry configuration",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-boot-linkcheck",
                "--bin",
                "acacia-runtime-qemu",
                "--features",
                "bare",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly),
    );
    steps.push(
        Step::command(
            "formal.reachability.boot-linkcheck-desktop",
            "compile the reviewed desktop boot probe entry configuration",
            "cargo",
            vec![
                "check",
                "-p",
                "acacia-boot-linkcheck",
                "--bin",
                "acacia-runtime-desktop-probe",
                "--features",
                "desktop",
            ],
        )
        .with_evidence(EvidencePolicy::CompileOnly)
        .requiring_host(HostPlatform::UnixDesktop),
    );
    steps
}

pub(crate) fn formal_materializer_step() -> Step {
    Step::command(
        "formal.materialize-structure",
        "materialize live formal catalog and completeness inventory",
        "cargo",
        vec!["run", "-p", "acacia-dev", "--", "formal-materialize"],
    )
    .producing_workspace_artifact(FORMAL_CATALOG_ARTIFACT)
    .producing_workspace_artifact(FORMAL_INVENTORY_ARTIFACT)
    .requiring_host(HostPlatform::UnixDesktop)
    .no_cache()
}

pub(crate) fn formal_gate_step() -> Step {
    Step::command(
        "formal.structure-gate",
        "require complete formal evidence for release scope",
        "cargo",
        vec![
            "run",
            "-p",
            "acacia-validation",
            "--bin",
            "validation",
            "--",
            "check-structure",
            "--inventory",
            FORMAL_INVENTORY_ARTIFACT,
            FORMAL_CATALOG_ARTIFACT,
        ],
    )
    .requiring_workspace_artifact(FORMAL_CATALOG_ARTIFACT)
    .requiring_workspace_artifact(FORMAL_INVENTORY_ARTIFACT)
    .requiring_host(HostPlatform::UnixDesktop)
    // The gate builds the validation binary before it can read the catalog, and
    // it shares the Cargo lock with every other step the runner has in flight,
    // so the default budget is not enough for a cold build.
    .with_timeout(Duration::from_secs(600))
    .no_cache()
}

pub(crate) fn formal_structure_steps() -> Vec<Step> {
    vec![formal_materializer_step(), formal_gate_step()]
}

pub(crate) fn validate_formal_structure_plan(steps: &[Step]) -> Result<(), String> {
    if let Some(consumer_index) = steps
        .iter()
        .position(|step| step.id.as_str() == "formal.structure-gate")
    {
        exact_materializer_for_consumer(steps, consumer_index)?;
    } else if let Some(producer) = steps
        .iter()
        .find(|step| step.id.as_str() == "formal.materialize-structure")
    {
        validate_step_fields(
            producer,
            &formal_materializer_step(),
            "formal.materialize-structure has a substituted",
        )?;
        validate_exclusive_outputs(steps, producer, steps.len())?;
    }
    Ok(())
}

pub(crate) fn exact_materializer_for_consumer(
    steps: &[Step],
    consumer_index: usize,
) -> Result<&Step, String> {
    let consumer = steps
        .get(consumer_index)
        .ok_or_else(|| "formal structure consumer index is outside the selected plan".to_owned())?;
    let expected_producer = formal_materializer_step();
    let expected_consumer = formal_gate_step();
    validate_step_fields(
        consumer,
        &expected_consumer,
        "formal.structure-gate has a substituted",
    )?;

    let materializers = steps
        .iter()
        .enumerate()
        .filter(|(_, step)| step.id == expected_producer.id)
        .collect::<Vec<_>>();
    let [(producer_index, producer)] = materializers.as_slice() else {
        return Err(
            "formal.structure-gate requires one unique selected exact producer `formal.materialize-structure`"
                .to_owned(),
        );
    };
    if *producer_index >= consumer_index {
        return Err(
            "formal.structure-gate requires its exact materializer to execute earlier".to_owned(),
        );
    }
    validate_step_fields(
        producer,
        &expected_producer,
        "formal.materialize-structure has a substituted",
    )?;
    if producer_index.checked_add(1) != Some(consumer_index) {
        return Err(
            "formal.materialize-structure must immediately precede formal.structure-gate"
                .to_owned(),
        );
    }
    validate_exclusive_outputs(steps, producer, consumer_index)?;
    Ok(producer)
}

fn validate_exclusive_outputs(
    steps: &[Step],
    producer: &Step,
    consumer_index: usize,
) -> Result<(), String> {
    if let Some((index, candidate)) = steps.iter().enumerate().find(|(_, candidate)| {
        !std::ptr::eq(*candidate, producer)
            && candidate.produced_artifacts.iter().any(|produced| {
                producer
                    .produced_artifacts
                    .iter()
                    .any(|protected| produced.path.eq_ignore_ascii_case(protected.path))
            })
    }) {
        let ordering = if index < consumer_index {
            "before"
        } else {
            "after"
        };
        return Err(format!(
            "formal artifacts must be produced exclusively by `formal.materialize-structure`; step `{}` also produces a protected path {ordering} the consumer",
            candidate.id.as_str()
        ));
    }
    Ok(())
}

fn validate_step_fields(actual: &Step, expected: &Step, prefix: &str) -> Result<(), String> {
    let mismatch = if actual.id != expected.id {
        Some("step ID")
    } else if actual.name != expected.name {
        Some("display name")
    } else if actual.program != expected.program {
        Some("program")
    } else if actual.args != expected.args {
        Some("arguments")
    } else if actual.evidence_policy != EvidencePolicy::MaintenanceCommand
        || actual.evidence_policy != expected.evidence_policy
    {
        Some("evidence policy")
    } else if actual.env != expected.env {
        Some("environment")
    } else if actual.workspace_env != expected.workspace_env {
        Some("workspace environment")
    } else if actual.kind != expected.kind {
        Some("step kind")
    } else if actual.produced_artifacts != expected.produced_artifacts {
        Some("produced artifact contract")
    } else if actual.evidence_artifacts != expected.evidence_artifacts {
        Some("evidence artifact contract")
    } else if actual.required_artifacts != expected.required_artifacts {
        Some("required artifact contract")
    } else if actual.timeout != expected.timeout {
        Some("timeout")
    } else if actual.no_cache != expected.no_cache {
        Some("cache policy")
    } else {
        None
    };
    match mismatch {
        Some(field) => Err(format!(
            "{prefix} {field}; the exact canonical formal structure contract is required"
        )),
        None => Ok(()),
    }
}
