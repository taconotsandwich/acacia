use super::*;
use crate::verify::StepKind;

/// Most fixture rows describe a step nothing has recorded yet, which is the
/// state every row is authored in.
fn parse_shard(batch: &str, bytes: &'static [u8]) -> Result<Vec<Row>, String> {
    parse_shard_with(batch, bytes, &inventories::Shard::new())
}

fn source(rows: &str) -> &'static [u8] {
    let text = format!("{HEADER}\n{rows}");
    Box::leak(text.into_boxed_str()).as_bytes()
}

fn row(step: &str, package: &str, fields: [&str; 6]) -> String {
    row_with_capability(step, package, fields, "none")
}

fn row_with_capability(
    step: &str,
    package: &str,
    fields: [&str; 6],
    capability: &str,
) -> String {
    let [selection, args, target, required, ignored, fixture] = fields;
    format!(
        "{step}\tE9 fixture\t{package}\t{selection}\t{args}\t{target}\t{required}\t{ignored}\t120\t{fixture}\t{capability}\n"
    )
}

#[test]
fn header_only_shard_is_a_valid_inactive_batch() {
    assert!(parse_shard("e9", source("")).unwrap().is_empty());
}

/// A recorded section for `breadth.e9.core`, so the sentinel rules have a
/// measurement to check the row against.
fn core_inventory(names: &[&str]) -> inventories::Shard {
    inventories::Shard::from([(
        inventories::InventoryKey {
            step_id: "breadth.e9.core".to_owned(),
            package: "acacia-core".to_owned(),
            target_key: "lib".to_owned(),
            host: None,
        },
        names.iter().map(|name| (*name).to_owned()).collect(),
    )])
}

#[test]
fn parser_holds_sentinels_against_the_recorded_inventory() {
    let no_sentinel = row(
        "breadth.e9.core",
        "acacia-core",
        ["wide", "test|-p|acacia-core", "lib", "-", "-", "none"],
    );
    let error = parse_shard_with(
        "e9",
        source(&no_sentinel),
        &core_inventory(&["core::tests::alpha"]),
    )
    .unwrap_err();
    assert!(error.contains("semantic sentinel"), "{error}");

    let unrecorded_sentinel = row(
        "breadth.e9.core",
        "acacia-core",
        ["wide", "test|-p|acacia-core", "lib", "sentinel", "-", "none"],
    );
    let error = parse_shard_with(
        "e9",
        source(&unrecorded_sentinel),
        &core_inventory(&["core::tests::alpha"]),
    )
    .unwrap_err();
    assert!(error.contains("requires `sentinel`"), "{error}");

    parse_shard_with(
        "e9",
        source(&unrecorded_sentinel),
        &core_inventory(&["sentinel"]),
    )
    .expect("a sentinel the inventory lists is exactly what the row must assert");

    parse_shard_with("e9", source(&no_sentinel), &core_inventory(&[]))
        .expect("a suite that runs nothing has nothing to vouch for");

    parse_shard_with("e9", source(&unrecorded_sentinel), &core_inventory(&[]))
        .expect("an empty recording must reach its first execution");
}

#[test]
fn parser_rejects_inconsistent_suite_records() {
    let first = row(
        "breadth.e9.core",
        "acacia-core",
        [
            "explicit",
            "test|-p|acacia-core|--lib",
            "doc:acacia_core",
            "-",
            "-",
            "none",
        ],
    );
    let second = row(
        "breadth.e9.core",
        "acacia-core",
        [
            "wide",
            "test|-p|acacia-core",
            "lib",
            "sentinel",
            "-",
            "none",
        ],
    );
    let error = parse_shard("e9", source(&(first + &second))).unwrap_err();
    assert!(
        error.contains("inconsistent command fields")
            || error.contains("strictly sorted"),
        "{error}"
    );

    let doc = row_with_capability(
        "breadth.e9.core",
        "acacia-core",
        [
            "wide",
            "test|-p|acacia-core",
            "doc:acacia_core",
            "-",
            "-",
            "none",
        ],
        "none",
    );
    let lib = row_with_capability(
        "breadth.e9.core",
        "acacia-core",
        [
            "wide",
            "test|-p|acacia-core",
            "lib",
            "sentinel",
            "-",
            "none",
        ],
        "gpu-adapter",
    );
    let error = parse_shard("e9", source(&(doc + &lib))).unwrap_err();
    assert!(error.contains("inconsistent command fields"), "{error}");
}

#[test]
fn parser_rejects_wrong_packages_targets_and_name_ledgers() {
    let wrong_package = row(
        "breadth.e9.core",
        "acacia-core",
        [
            "explicit",
            "test|-p|acacia-render|--lib",
            "lib",
            "sentinel",
            "-",
            "none",
        ],
    );
    assert!(
        parse_shard("e9", source(&wrong_package))
            .unwrap_err()
            .contains("exactly once")
    );

    let overlap = row(
        "breadth.e9.core",
        "acacia-core",
        [
            "explicit",
            "test|-p|acacia-core|--test|phase_gate",
            "test:phase_gate",
            "sentinel",
            "sentinel",
            "none",
        ],
    );
    assert!(
        parse_shard("e9", source(&overlap))
            .unwrap_err()
            .contains("both required and ignored")
    );
}

#[test]
fn parser_accepts_import_worker_for_closed_owner_allowlist() {
    for package in [
        "acacia-build",
        "acacia-editor-cli",
        "acacia-editor-shell",
        "acacia-import",
    ] {
        let args = format!("test|-p|{package}");
        let fixture = row(
            "breadth.e9.import-worker",
            package,
            [
                "wide",
                &args,
                "lib",
                "sentinel",
                "-",
                "import-worker",
        ],
        );

        let rows = parse_shard("e9", source(&fixture)).unwrap();
        assert_eq!(rows[0].fixture, Fixture::ImportWorker);
    }
}

#[test]
fn parser_rejects_import_worker_for_unrelated_owner() {
    let wrong_fixture = row(
        "breadth.e9.core",
        "acacia-core",
        [
            "wide",
            "test|-p|acacia-core",
            "lib",
            "sentinel",
            "-",
            "import-worker",
        ],
    );
    let error = parse_shard("e9", source(&wrong_fixture)).unwrap_err();
    assert!(error.contains("import worker"), "{error}");
    assert!(error.contains("acacia-core"), "{error}");
}

#[test]
fn parser_scopes_the_sibling_import_worker_to_its_resolving_package() {
    let accepted = row(
        "breadth.e9.build",
        "acacia-build",
        [
            "wide",
            "test|-p|acacia-build",
            "lib",
            "sentinel",
            "-",
            "sibling-import-worker",
        ],
    );
    let rows = parse_shard("e9", source(&accepted)).unwrap();
    assert_eq!(rows[0].fixture, Fixture::SiblingImportWorker);

    let rejected = row(
        "breadth.e9.import",
        "acacia-import",
        [
            "wide",
            "test|-p|acacia-import",
            "lib",
            "sentinel",
            "-",
            "sibling-import-worker",
        ],
    );
    let error = parse_shard("e9", source(&rejected)).unwrap_err();
    assert!(error.contains("sibling import worker"), "{error}");
    assert!(error.contains("acacia-import"), "{error}");
}

#[test]
fn builder_orders_the_sibling_import_worker_behind_its_staging_step() {
    let rows = parse_shard("e9",
        source(&row(
            "breadth.e9.build",
            "acacia-build",
            [
                "explicit",
                "test|-p|acacia-build|--lib|sentinel|--|--ignored|--exact|--test-threads=1",
                "lib",
                "sentinel",
                "-",
                "sibling-import-worker",
        ],
        )),
    )
    .unwrap();
    let steps = build_steps(rows).unwrap();

    assert_eq!(
        steps[0].required_artifacts[0].path,
        crate::verify::verify_steps::IMPORT_FIXTURE_WORKER
    );
    assert_eq!(
        steps[0].dependencies,
        vec![crate::verify::verify_steps::BUILD_IMPORT_WORKER_FIXTURE]
    );
    // The staged sibling, not an environment variable, is what this suite reads.
    assert!(steps[0].workspace_env.is_empty());
    assert!(steps[0].configuration_error().is_none());
}

#[test]
fn the_sibling_staging_step_leads_the_catalog_and_consumes_the_built_worker() {
    let steps = crate::verify::verify_steps::breadth_steps();
    let staging = &steps[0];
    assert_eq!(
        staging.id.as_str(),
        crate::verify::verify_steps::BUILD_IMPORT_WORKER_FIXTURE
    );
    assert_eq!(
        staging.args,
        vec![
            "run",
            "-p",
            "acacia-dev",
            "--",
            "build-import-fixture",
            crate::verify::verify_steps::IMPORT_FIXTURE_WORKER,
        ]
    );
    assert_eq!(staging.required_artifacts.len(), 1);
    assert_eq!(
        staging.required_artifacts[0].path,
        crate::verify::verify_steps::IMPORT_FIXTURE_WORKER
    );
    assert!(staging.produced_artifacts.is_empty());
    assert!(staging.no_cache, "the staged sibling cannot be cache-proven");
    assert_eq!(
        staging.kind,
        StepKind::HostRequired(HostPlatform::MacOsAarch64)
    );
    assert!(steps[1..]
        .iter()
        .all(|step| step.id.as_str().starts_with("breadth.")));
}

#[test]
fn parser_scopes_acceptance_executables_to_the_acceptance_package() {
    let accepted = row(
        "breadth.e9.acceptance",
        "acacia-acceptance",
        [
            "wide",
            "test|-p|acacia-acceptance",
            "lib",
            "sentinel",
            "-",
            "acceptance-executables",
        ],
    );
    let rows = parse_shard("e9", source(&accepted)).unwrap();
    assert_eq!(rows[0].fixture, Fixture::AcceptanceExecutables);

    let rejected = row(
        "breadth.e9.core",
        "acacia-core",
        [
            "wide",
            "test|-p|acacia-core",
            "lib",
            "sentinel",
            "-",
            "acceptance-executables",
        ],
    );
    let error = parse_shard("e9", source(&rejected)).unwrap_err();
    assert!(error.contains("acceptance executables"), "{error}");
    assert!(error.contains("acacia-core"), "{error}");
}

#[test]
fn parser_accepts_exact_ignored_doctest_names() {
    let ignored =
        "crates/acacia-core/src/lib.rs - first (line 10);crates/acacia-core/src/lib.rs - second (line 20)";
    let rows = parse_shard("e9",
        source(&row(
            "breadth.e9.core",
            "acacia-core",
            [
                "wide",
                "test|-p|acacia-core",
                "doc:acacia_core",
                "-",
                ignored,
                "none",
        ],
        )),
    )
    .unwrap();

    assert_eq!(rows[0].ignored.join(";"), ignored);
}

#[test]
fn builder_uses_existing_libtest_policy_and_mac_heat_limits() {
    let rows = parse_shard("e9",
        source(&row(
            "breadth.e9.core",
            "acacia-core",
            [
                "explicit",
                "test|-p|acacia-core|--lib",
                "lib",
                "sentinel",
                "-",
                "none",
        ],
        )),
    )
    .unwrap();
    let steps = build_steps(rows).unwrap();
    assert_eq!(steps.len(), 1);
    assert_eq!(
        steps[0].kind,
        StepKind::HostRequired(HostPlatform::MacOsAarch64)
    );
    assert!(matches!(
        steps[0].evidence_policy,
        EvidencePolicy::LibtestTarget(_)
    ));
    assert!(steps[0].env.contains(&("CARGO_BUILD_JOBS", "4")));
    assert!(steps[0].env.contains(&("RUST_TEST_THREADS", "1")));
}

#[test]
fn builder_derives_ignored_selection_and_required_capability_from_the_command() {
    let rows = parse_shard("e9",
        source(&row_with_capability(
            "breadth.e9.core",
            "acacia-core",
            [
                "explicit",
                "test|-p|acacia-core|--lib|sentinel|--|--ignored|--exact|--test-threads=1",
                "lib",
                "sentinel",
                "-",
                "none",
        ],
            "audio-output-device",
        )),
    )
    .unwrap();
    let steps = build_steps(rows).unwrap();

    let EvidencePolicy::RequiredCapability(required) = &steps[0].evidence_policy else {
        panic!("audio output evidence must require its capability");
    };
    assert_eq!(
        required.capability,
        RequiredCapabilityKind::AudioOutputDevice
    );
    let EvidencePolicy::LibtestTarget(target) = required.oracle.as_ref() else {
        panic!("audio output capability must wrap libtest evidence");
    };
    assert_eq!(target.selection.filter, Some("sentinel"));
    assert!(target.selection.exact);
    assert!(target.selection.ignored_only);
    assert!(!target.selection.include_ignored);
}

#[test]
fn gpu_capability_enables_fail_closed_device_policy() {
    let rows = parse_shard("e9",
        source(&row_with_capability(
            "breadth.e9.core",
            "acacia-core",
            [
                "explicit",
                "test|-p|acacia-core|--lib",
                "lib",
                "sentinel",
                "-",
                "none",
        ],
            "gpu-adapter",
        )),
    )
    .unwrap();
    let steps = build_steps(rows).unwrap();

    assert!(steps[0].env.contains(&("ACACIA_REQUIRE_GPU", "1")));
    assert!(steps[0]
        .env
        .contains(&("ACACIA_GPU_TEST_ADAPTER", "hardware")));
    assert!(!steps[0]
        .env
        .iter()
        .any(|(key, _)| *key == "RUST_TEST_THREADS"));
    assert!(steps[0].configuration_error().is_none());
}

#[test]
fn dotnet_toolchain_capability_serializes_managed_fixture_builds() {
    let rows = parse_shard(
        "e9",
        source(&row_with_capability(
            "breadth.e9.core",
            "acacia-core",
            [
                "explicit",
                "test|-p|acacia-core|--lib",
                "lib",
                "sentinel",
                "-",
                "none",
            ],
            "dotnet-toolchain",
        )),
    )
    .unwrap();
    let steps = build_steps(rows).unwrap();

    assert!(matches!(
        steps[0].evidence_policy,
        EvidencePolicy::LibtestTarget(_)
    ));
    assert_eq!(
        steps[0].scheduling_resources(),
        vec![StepResource::DotnetOutput]
    );
}
