use super::*;

/// A custom profile, as `profile::resolve` returns it for
/// `--engine-profile acacia-physics2d`.
fn profile() -> EngineProfile {
    EngineProfile {
        selector: "acacia-physics2d".to_string(),
        label: "custom".to_string(),
        source: "given".to_string(),
        enabled: ["acacia-core", "acacia-physics", "acacia-physics2d"]
            .map(str::to_string)
            .to_vec(),
    }
}

fn arguments(command: &Command) -> Vec<String> {
    command
        .get_args()
        .map(|arg| arg.to_str().unwrap().to_string())
        .collect()
}

#[test]
fn every_plan_and_baseline_of_a_run_gets_the_one_engine_profile() {
    let root = Path::new("/checkout");
    let gate = gate();
    let tiers = ["host".to_string()];
    let cross = ["web".to_string()];
    let loading = plan_command(root, &tiers, &cross, gate.profile(), &[]);
    assert_eq!(
        arguments(&loading),
        [
            "plan",
            "host",
            "--skip-tier",
            "web",
            "--engine-profile",
            "acacia-physics2d",
            "--json"
        ]
    );
    let steps = ["breadth.ready".to_string()];
    assert_eq!(
        arguments(&gate.plan_command(root, &steps)),
        [
            "plan",
            "host",
            "--skip-tier",
            "web",
            "--engine-profile",
            "acacia-physics2d",
            "--step",
            "breadth.ready",
            "--json"
        ]
    );
    let baseline = gate
        .baseline_command(root, &steps, Path::new("/checkout/target/mutants/ready/baseline"))
        .unwrap();
    assert_eq!(
        arguments(&baseline),
        [
            "check",
            "host",
            "--skip-tier",
            "web",
            "--engine-profile",
            "acacia-physics2d",
            "--step",
            "breadth.ready",
            "--log-dir",
            "/checkout/target/mutants/ready/baseline"
        ]
    );
    for command in [&loading, &baseline] {
        assert_eq!(command.get_program(), "just");
        assert_eq!(command.get_current_dir(), Some(root));
    }
}

fn profile_gate() -> Gate {
    Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "breadth.scoped", "command": ["cargo", "test", "-p", "scoped", "--features", "near"]}
                ],
                "left_out": [
                    {"id": "breadth.scoped.far", "missing_hosts": [], "profile_reason": "outside profile",
                     "command": ["cargo", "test", "-p", "scoped", "--features", "far"]},
                    {"id": "breadth.wide", "missing_hosts": [], "profile_reason": "full only"},
                    {"id": "breadth.wide.narrow", "missing_hosts": [], "profile_reason": "outside profile"},
                    {"id": "breadth.remote", "missing_hosts": ["windows"], "profile_reason": "outside profile"},
                    {"id": "fast.solo-tests", "kind": "libtest", "group": "solo[]", "missing_hosts": [],
                     "profile_reason": "outside profile"},
                    {"id": "setup.full", "missing_hosts": [], "profile_reason": "full only"},
                    {"id": "breadth.after-profile", "missing_hosts": [], "missing_producers": ["setup.full"]},
                    {"id": "setup.macos", "missing_hosts": ["macos"]},
                    {"id": "breadth.after-host", "missing_hosts": [], "missing_producers": ["setup.macos"]}
                ]
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    )
}

#[test]
fn a_step_the_engine_profile_leaves_out_is_no_test_of_its_package() {
    let gate = profile_gate();
    // The package runs only the step the profile keeps: its baseline and the
    // features of its mutation build come from that step alone.
    assert_eq!(gate.package("scoped"), PackageGate::In);
    assert_eq!(gate.package_steps("scoped", &[]), ["breadth.scoped"]);
    let features = gate.step_features("scoped");
    assert_eq!(features.len(), 1);
    assert_eq!(features[0].listed, ["near"]);
    assert_eq!(
        gate.left_out_by_profile("scoped"),
        [("breadth.scoped.far", "outside profile")]
    );
    assert!(gate.left_out_by_profile("remote").is_empty());
    assert_eq!(
        left_out_by_profile_line("scoped", &gate.left_out_by_profile("scoped")).unwrap(),
        "==> Left out by the engine profile, not run as tests of scoped: breadth.scoped.far (outside profile)"
    );
    assert_eq!(left_out_by_profile_line("ready", &[]), None);

    // A package whose every step the profile leaves out has no test here.
    assert_eq!(
        gate.package("wide"),
        PackageGate::OutsideProfile(vec!["full only".to_string(), "outside profile".to_string()])
    );
    assert_eq!(
        gate.package("solo"),
        PackageGate::OutsideProfile(vec!["outside profile".to_string()])
    );
    assert_eq!(
        gate.package("after-profile"),
        PackageGate::OutsideProfile(vec!["after setup.full".to_string()])
    );
    assert_eq!(gate.package("after-host"), PackageGate::LeftOut(Vec::new()));
    assert!(gate.package_steps("wide", &[]).is_empty());
    // Another host's step stays out for its host, whatever the profile.
    assert_eq!(
        gate.package("remote"),
        PackageGate::LeftOut(vec!["windows".to_string()])
    );

    let names = ["scoped", "wide", "solo", "after-profile", "after-host", "remote"].map(str::to_string);
    assert_eq!(gate.admit(&names), ["scoped"]);
    assert!(gate.require_package("scoped").is_ok());
    let error = gate.require_package("wide").unwrap_err();
    assert_eq!(
        error,
        "package wide is left out by engine profile custom (given, 3 packages) (full only, outside profile); \
         name the comma list of its packages in --engine-profile"
    );
}

#[test]
fn a_baseline_step_left_out_names_why() {
    let by_host = LeftOut {
        missing_hosts: vec!["windows".to_string()],
        profile_reason: Some("outside profile".to_string()),
    };
    assert_eq!(by_host.reason(), "; it needs hosts: windows");
    let by_profile = LeftOut {
        missing_hosts: Vec::new(),
        profile_reason: Some("full only".to_string()),
    };
    assert_eq!(by_profile.reason(), "; the engine profile leaves it out (full only)");
    assert_eq!(LeftOut::default().reason(), "; it needs hosts: an unavailable producer");
}

fn gate() -> Gate {
    Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [{"id": "breadth.ready", "env": {}}],
                "left_out": [{"id": "breadth.windows-only", "missing_hosts": ["windows"]}]
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    )
}

#[test]
fn plan_gate_distinguishes_in_left_out_and_missing_breadth_steps() {
    assert_eq!(gate().package("ready"), PackageGate::In);
    assert_eq!(
        gate().package("windows-only"),
        PackageGate::LeftOut(vec!["windows".to_string()])
    );
    assert_eq!(gate().package("absent"), PackageGate::Missing);
}

fn variant_gate() -> Gate {
    Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "breadth.audio.device", "env": {}},
                    {"id": "breadth.audio.full", "env": {}},
                    {"id": "breadth.audio-io", "env": {}},
                    {"id": "breadth.mixed.full", "env": {}},
                    {"id": "breadth.helper", "env": {}}
                ],
                "left_out": [
                    {"id": "breadth.mixed.apple", "missing_hosts": ["macos"]},
                    {"id": "breadth.devices.android", "missing_hosts": ["android"]},
                    {"id": "breadth.devices.apple", "missing_hosts": ["macos", "ios"]}
                ]
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    )
}

#[test]
fn variant_only_packages_are_in_through_their_variant_steps() {
    let gate = variant_gate();
    assert_eq!(gate.package("audio"), PackageGate::In);
    assert_eq!(
        gate.package_steps("audio", &[]),
        ["breadth.audio.device", "breadth.audio.full"]
    );
}

#[test]
fn package_steps_never_take_a_longer_package_name() {
    let gate = variant_gate();
    assert_eq!(gate.package_steps("audio-io", &[]), ["breadth.audio-io"]);
    assert_eq!(gate.package("aud"), PackageGate::Missing);
    assert_eq!(gate.package_steps("aud", &[]), Vec::<String>::new());
}

#[test]
fn partly_left_out_packages_run_their_host_steps() {
    let gate = variant_gate();
    assert_eq!(gate.package("mixed"), PackageGate::In);
    assert_eq!(gate.package_steps("mixed", &[]), ["breadth.mixed.full"]);
}

#[test]
fn wholly_left_out_variants_name_every_missing_host() {
    assert_eq!(
        variant_gate().package("devices"),
        PackageGate::LeftOut(vec!["android".to_string(), "ios".to_string(), "macos".to_string()])
    );
}

#[test]
fn package_steps_add_each_test_package_once() {
    let test_packages = ["helper".to_string(), "audio".to_string()];
    assert_eq!(
        variant_gate().package_steps("audio", &test_packages),
        ["breadth.audio.device", "breadth.audio.full", "breadth.helper"]
    );
}

#[test]
fn environment_merge_keeps_fixture_values_and_refuses_conflicts() {
    let first = PlanStep {
        id: "breadth.game".to_string(),
        env: BTreeMap::from([
            ("ACACIA_FIXTURE".to_string(), "/fixtures/worker".to_string()),
            ("CARGO_TARGET_DIR".to_string(), "/baseline/target".to_string()),
        ]),
        ..PlanStep::default()
    };
    let same = PlanStep {
        id: "breadth.tests".to_string(),
        env: BTreeMap::from([("ACACIA_FIXTURE".to_string(), "/fixtures/worker".to_string())]),
        ..PlanStep::default()
    };
    assert_eq!(
        merge_environment(&[first.clone(), same]).unwrap(),
        BTreeMap::from([("ACACIA_FIXTURE".to_string(), "/fixtures/worker".to_string())])
    );
    let conflicting = PlanStep {
        id: "breadth.other-tests".to_string(),
        env: BTreeMap::from([("ACACIA_FIXTURE".to_string(), "/fixtures/other".to_string())]),
        ..PlanStep::default()
    };
    let error = merge_environment(&[first, conflicting]).unwrap_err();
    assert!(error.contains("breadth.game"));
    assert!(error.contains("breadth.other-tests"));
}

#[test]
fn a_package_is_built_with_what_each_of_its_breadth_steps_turns_on() {
    let gate = Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "breadth.audio.device", "command": ["cargo", "test", "-p", "audio"]},
                    {"id": "breadth.audio.full", "command": ["cargo", "test", "-p", "audio", "--all-features"]},
                    {"id": "breadth.audio-io", "command": ["cargo", "test", "-p", "audio-io", "--features", "wav"]},
                    {"id": "breadth.recipe", "command": null}
                ],
                "left_out": []
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    );
    let steps = gate.step_features("audio");
    assert_eq!(steps.len(), 2);
    assert!(!steps[0].all && steps[1].all, "{steps:?}");
    assert_eq!(gate.step_features("audio-io")[0].listed, ["wav"]);
    assert!(gate.step_features("absent").is_empty());
    // A step that runs a recipe has no cargo command: it builds the default
    // features.
    assert_eq!(
        gate.step_features("recipe"),
        [step_features(&[])],
        "a recipe step keeps the defaults"
    );
}

#[test]
fn package_output_uses_the_shard_name() {
    let root = Path::new("/workspace");
    assert_eq!(
        package_output(root, "acacia-audio-io", None).unwrap(),
        PathBuf::from("/workspace/target/mutants/acacia-audio-io")
    );
    assert_eq!(
        package_output(root, "acacia-audio-io", Some("0/8")).unwrap(),
        PathBuf::from("/workspace/target/mutants/acacia-audio-io-0-of-8")
    );
}

#[test]
fn mutation_timeout_is_at_least_two_minutes_and_five_baselines() {
    assert_eq!(timeout(Duration::from_secs(1)), 120);
    assert_eq!(timeout(Duration::from_secs(31)), 155);
}

/// The breadth steps of `variant_gate`, with or without named test steps
/// for its packages and others.
fn plan_with(named: &str) -> Gate {
    let json = format!(
        r#"{{
            "steps": [
                {{"id": "breadth.audio.device", "command": ["cargo", "test", "-p", "audio"]}},
                {{"id": "breadth.audio.full", "command": ["cargo", "test", "-p", "audio", "--all-features"]}},
                {{"id": "breadth.audio-io", "env": {{"IO": "1"}}}},
                {{"id": "breadth.mixed.full"}}
                {named}
            ],
            "left_out": [
                {{"id": "breadth.mixed.apple", "missing_hosts": ["macos"]}},
                {{"id": "breadth.devices.android", "missing_hosts": ["android"]}}
            ]
        }}"#
    );
    Gate::from_plan(
        parse_plan(json.as_bytes()).unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    )
}

const NAMED: &str = r#",
    {"id": "fast.audio-tests", "kind": "libtest", "group": "audio[]"},
    {"id": "fast.devices-tests", "kind": "libtest", "group": "devices[]"},
    {"id": "fast.tree-tests", "kind": "libtest", "group": "tree[default]",
     "list": ["cargo", "test", "--package", "tree", "--locked", "--no-run"]},
    {"id": "editor.tree-io", "kind": "libtest", "group": "tree[io] target-dir=target/tree-io",
     "list": ["cargo", "test", "--package", "tree", "--features", "io", "--no-run"]},
    {"id": "player.tree-native", "kind": "libtest", "group": "tree[] CARGO_INCREMENTAL=0"},
    {"id": "fast.tree-runner", "kind": "nextest", "group": "tree[]"},
    {"id": "release.tree-build", "kind": "libtest", "group": "tree[] profile=release"},
    {"id": "web.tree-tests", "kind": "libtest", "group": "tree[] target=wasm32-unknown-unknown"},
    {"id": "fast.tree-docs", "kind": null, "group": "tree[]"},
    {"id": "fast.pair-tests", "kind": "libtest", "group": "pair[] ANY=1"}"#;

#[test]
fn named_steps_leave_every_breadth_package_as_it_was() {
    let breadth = plan_with("");
    let widened = plan_with(NAMED);
    for package in ["audio", "audio-io", "mixed", "devices", "absent"] {
        assert_eq!(widened.package(package), breadth.package(package), "{package}");
        assert_eq!(
            widened.package_steps(package, &[]),
            breadth.package_steps(package, &[]),
            "{package}"
        );
        assert_eq!(
            widened.step_features(package),
            breadth.step_features(package),
            "{package}"
        );
    }
}

#[test]
fn a_package_without_a_breadth_step_is_tested_through_its_single_package_steps() {
    let gate = plan_with(NAMED);
    assert_eq!(
        gate.package("tree"),
        PackageGate::Named(vec![
            "editor.tree-io".to_string(),
            "fast.tree-tests".to_string(),
            "player.tree-native".to_string(),
        ])
    );
    assert_eq!(
        gate.package_steps("tree", &[]),
        ["editor.tree-io", "fast.tree-tests", "player.tree-native"]
    );
    let features = gate.step_features("tree");
    assert_eq!(features.len(), 4);
    assert_eq!(features[0].listed, ["io"]);
    assert!(features[0].default && !features[0].all);
    assert!(features[1].default && features[1].listed.is_empty());
    // Steps with no command or list read their group features directly (`tree[]`
    // builds without default features).
    assert!(!features[2].default && features[2].listed.is_empty());
    assert!(!features[3].default && features[3].listed.is_empty());
    // Nextest, release, cross and recipe steps, and a group set apart by
    // another variable, are other builds for baseline gating.
    assert_eq!(gate.package("pair"), PackageGate::Missing);
}

#[test]
fn a_package_whose_single_package_steps_need_other_hosts_is_left_out() {
    let gate = plan_with(
        r#",
        {"id": "fast.solo-tests", "kind": "libtest", "group": "solo[]"}"#,
    );
    assert_eq!(
        gate.package("solo"),
        PackageGate::Named(vec!["fast.solo-tests".to_string()])
    );
    let gate = Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [],
                "left_out": [
                    {"id": "gpu.solo-decode", "kind": "libtest", "group": "solo[]", "missing_hosts": ["linux-x86_64"]},
                    {"id": "ui-mac.solo", "kind": "libtest", "group": "solo[] target=aarch64-apple-darwin",
                     "missing_hosts": ["macos-aarch64"]}
                ]
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    );
    assert_eq!(
        gate.package("solo"),
        PackageGate::LeftOut(vec!["linux-x86_64".to_string()])
    );
}

#[test]
fn only_a_bare_or_own_folder_libtest_group_names_one_host_package() {
    for (kind, group, package) in [
        (Some("libtest"), Some("tree[default]"), Some("tree")),
        (Some("libtest"), Some("tree[] target-dir=target/tree"), Some("tree")),
        (Some("libtest"), Some("tree[] CARGO_INCREMENTAL=0"), Some("tree")),
        (Some("libtest"), Some("tree[] target-dir="), None),
        (Some("libtest"), Some("tree[] target-dir=a b"), None),
        (Some("libtest"), Some("tree[] CARGO_INCREMENTAL=1"), None),
        (Some("libtest"), Some("tree[] profile=release"), None),
        (Some("libtest"), Some("tree"), None),
        (Some("libtest"), Some("[a]"), None),
        (Some("libtest"), None, None),
        (Some("nextest"), Some("tree[]"), None),
        (None, Some("tree[]"), None),
    ] {
        assert_eq!(single_package(kind, group), package, "{kind:?} {group:?}");
    }
}

#[test]
fn a_step_without_command_or_list_reads_its_group_features() {
    let gate = Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "fast.dev-tests-fixtures", "kind": "libtest",
                     "group": "acacia-dev-fixtures[benchmarks] target-dir=target/acacia-dev/fake-dev-tests"},
                    {"id": "fast.tilemap-group", "kind": "libtest",
                     "group": "tilemap-group[default,shader-authoring]"},
                    {"id": "fast.empty-group", "kind": "libtest",
                     "group": "empty-group[] CARGO_INCREMENTAL=0"}
                ],
                "left_out": []
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    );
    let steps = gate.step_features("acacia-dev-fixtures");
    assert_eq!(
        steps,
        [StepFeatures {
            all: false,
            default: false,
            listed: vec!["benchmarks".to_string()],
        }]
    );
    let declared = BTreeSet::from(["benchmarks", "default"]);
    let enabled = super::super::features::enabled("acacia-dev-fixtures", &declared, &steps);
    assert_eq!(
        enabled.iter().map(String::as_str).collect::<Vec<_>>(),
        ["acacia-dev-fixtures/benchmarks"]
    );

    assert_eq!(
        gate.step_features("tilemap-group"),
        [StepFeatures {
            all: false,
            default: true,
            listed: vec!["shader-authoring".to_string()],
        }]
    );
    assert_eq!(
        gate.step_features("empty-group"),
        [StepFeatures {
            all: false,
            default: false,
            listed: Vec::new(),
        }]
    );
}

#[test]
fn a_breadth_package_also_builds_features_from_its_unprobed_nextest_steps() {
    let gate = Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "breadth.tilemap", "kind": "libtest",
                     "group": "tilemap[navigation-2d]",
                     "command": ["cargo", "test", "-p", "tilemap", "--no-default-features",
                                 "--features", "navigation-2d"]},
                    {"id": "tilemap.viewport", "kind": "nextest",
                     "group": "tilemap[default]",
                     "list": ["cargo", "test", "--package", "tilemap", "--features", "render", "--no-run"]},
                    {"id": "tilemap.shader", "kind": "nextest",
                     "group": "tilemap[default,shader-authoring]"},
                    {"id": "tilemap.gpu", "kind": "nextest",
                     "group": "tilemap[gpu-only]",
                     "probe": ["gpu-adapter-any"]},
                    {"id": "tilemap.fixture", "kind": "nextest",
                     "group": "tilemap[fixture-only]",
                     "after": ["fixture.build"]},
                    {"id": "tilemap.folder", "kind": "nextest",
                     "group": "tilemap[folder-only]",
                     "folders": ["/tmp/fixture"]}
                ],
                "left_out": []
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    );
    assert_eq!(gate.package_steps("tilemap", &[]), ["breadth.tilemap"]);
    let steps = gate.step_features("tilemap");
    let declared = BTreeSet::from([
        "default",
        "fixture-only",
        "folder-only",
        "gpu-only",
        "navigation-2d",
        "render",
        "shader-authoring",
    ]);
    let enabled = super::super::features::enabled("tilemap", &declared, &steps);
    assert_eq!(
        enabled.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "tilemap/default",
            "tilemap/navigation-2d",
            "tilemap/render",
            "tilemap/shader-authoring",
        ]
    );
}

#[test]
fn baseline_matches_features_only_when_one_baseline_step_builds_the_exact_union() {
    let exact = Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "breadth.pkg", "kind": "libtest",
                     "group": "pkg[nav]",
                     "command": ["cargo", "test", "-p", "pkg", "--no-default-features", "--features", "nav"]},
                    {"id": "pkg.same", "kind": "nextest", "group": "pkg[nav]"}
                ],
                "left_out": []
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    );
    let declared = BTreeSet::from(["default", "nav", "render"]);
    let nav_only = vec![
        "--no-default-features".to_string(),
        "--features".to_string(),
        "pkg/nav".to_string(),
    ];
    assert!(exact.baseline_matches_features(
        &exact.package_steps("pkg", &[]),
        &[("pkg", declared.clone())],
        &nav_only,
    ));

    let widened = Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "breadth.pkg", "kind": "libtest",
                     "group": "pkg[nav]",
                     "command": ["cargo", "test", "-p", "pkg", "--no-default-features", "--features", "nav"]},
                    {"id": "pkg.render", "kind": "nextest", "group": "pkg[render]"}
                ],
                "left_out": []
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    );
    let nav_and_render = vec![
        "--no-default-features".to_string(),
        "--features".to_string(),
        "pkg/nav,pkg/render".to_string(),
    ];
    assert!(!widened.baseline_matches_features(
        &widened.package_steps("pkg", &[]),
        &[("pkg", declared.clone())],
        &nav_and_render,
    ));

    let split_named = Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "fast.a", "kind": "libtest", "group": "pkg[nav]"},
                    {"id": "fast.b", "kind": "libtest", "group": "pkg[render]"}
                ],
                "left_out": []
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    );
    assert!(!split_named.baseline_matches_features(
        &split_named.package_steps("pkg", &[]),
        &[("pkg", declared.clone())],
        &nav_and_render,
    ));

    let superset_named = Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "fast.a", "kind": "libtest", "group": "pkg[nav]"},
                    {"id": "fast.ab", "kind": "libtest", "group": "pkg[nav,render]"}
                ],
                "left_out": []
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    );
    assert!(superset_named.baseline_matches_features(
        &superset_named.package_steps("pkg", &[]),
        &[("pkg", declared.clone())],
        &nav_and_render,
    ));

    assert!(!exact.baseline_matches_features(
        &exact.package_steps("pkg", &[]),
        &[("pkg", declared.clone()), ("other", declared)],
        &nav_only,
    ));
}

#[test]
fn gpu_tier_steps_join_selection_only_when_host_has_a_usable_gpu() {
    let plan_json = br#"{
        "steps": [
            {"id": "breadth.ui-paint", "tiers": ["any"], "kind": "libtest",
             "group": "ui-paint[default]",
             "command": ["cargo", "test", "-p", "ui-paint", "--locked"]},
            {"id": "gpu.ui-layer-graph", "tiers": ["gpu", "host"], "kind": "libtest",
             "group": "ui-paint[default,shader-authoring]",
             "probe": ["gpu-adapter-any"],
             "env": {"ACACIA_REQUIRE_GPU": "1", "ACACIA_GPU_TEST_ADAPTER": "any", "LP_NUM_THREADS": "0"},
             "list": ["cargo", "test", "--package", "ui-paint", "--features", "shader-authoring", "--no-run"]},
            {"id": "gpu.ui-view-slots", "tiers": ["gpu", "dev-only-host"], "kind": "libtest",
             "group": "ui-paint[default]",
             "probe": ["gpu-adapter-any"],
             "env": {"ACACIA_REQUIRE_GPU": "1", "ACACIA_GPU_TEST_ADAPTER": "any", "LP_NUM_THREADS": "0"}},
            {"id": "fast.ui-non-gpu", "tiers": ["fast", "host"], "kind": "libtest",
             "group": "ui-paint[fast-only]"},
            {"id": "gpu.fixture", "tiers": ["gpu", "dev-only-host"], "kind": null, "group": null}
        ],
        "left_out": [
            {"id": "gpu.ui-profile-excluded", "tiers": ["gpu", "dev-only-host"], "kind": "libtest",
             "group": "ui-paint[extra]", "missing_hosts": [], "profile_reason": "full only"},
            {"id": "gpu.ui-other-host", "tiers": ["gpu", "macos"], "kind": "libtest",
             "group": "ui-paint[macos-only]", "missing_hosts": ["macos-aarch64"]}
        ]
    }"#;

    let without_gpu = Gate::from_plan(
        parse_plan(plan_json).unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    );
    assert_eq!(without_gpu.package("ui-paint"), PackageGate::In);
    assert_eq!(without_gpu.package_steps("ui-paint", &[]), ["breadth.ui-paint"]);
    let features = without_gpu.step_features("ui-paint");
    assert_eq!(features.len(), 1);
    assert!(features[0].default && features[0].listed.is_empty());
    assert!(without_gpu.left_out_by_profile("ui-paint").is_empty());
    assert!(
        without_gpu
            .gpu_environment(&["ui-paint".to_string()])
            .unwrap()
            .is_empty()
    );

    let with_gpu = Gate::from_plan(
        parse_plan(plan_json).unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Available("'RX 9070 XT' on Vulkan, driver 1, class Discrete".to_string()),
    );
    assert_eq!(with_gpu.package("ui-paint"), PackageGate::In);
    assert_eq!(
        with_gpu.package_steps("ui-paint", &[]),
        ["breadth.ui-paint", "gpu.ui-layer-graph", "gpu.ui-view-slots"]
    );
    let declared = BTreeSet::from(["default", "shader-authoring", "fast-only", "extra", "macos-only"]);
    let enabled = features::enabled("ui-paint", &declared, &with_gpu.step_features("ui-paint"));
    assert_eq!(
        enabled.iter().map(String::as_str).collect::<Vec<_>>(),
        ["ui-paint/default", "ui-paint/shader-authoring"]
    );
    assert_eq!(
        with_gpu.left_out_by_profile("ui-paint"),
        [("gpu.ui-profile-excluded", "full only")]
    );
    assert_eq!(
        with_gpu.gpu_environment(&["ui-paint".to_string()]).unwrap(),
        BTreeMap::from([
            ("ACACIA_GPU_TEST_ADAPTER".to_string(), "any".to_string()),
            ("ACACIA_REQUIRE_GPU".to_string(), "1".to_string()),
            ("LP_NUM_THREADS".to_string(), "0".to_string()),
        ])
    );
}

#[test]
fn a_gpu_step_sorting_before_breadth_still_admits_the_package_as_breadth() {
    let gate = Gate::from_plan(
        parse_plan(
            br#"{
                "steps": [
                    {"id": "a.gpu-test", "tiers": ["gpu"], "kind": "libtest", "group": "pkg[default]"},
                    {"id": "breadth.pkg", "tiers": ["any"], "kind": "libtest", "group": "pkg[default]"}
                ],
                "left_out": []
            }"#,
        )
        .unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Available("'GPU' on Vulkan, driver 1, class Discrete".to_string()),
    );
    assert_eq!(gate.package("pkg"), PackageGate::In);
    assert_eq!(gate.package_steps("pkg", &[]), ["a.gpu-test", "breadth.pkg"]);
}

#[test]
fn adapter_policy_merge_narrows_any_to_required_policy_and_refuses_conflicts() {
    let step = |id: &str, adapter: &str, optional: bool| PlanStep {
        id: id.to_string(),
        env: BTreeMap::from([
            ("ACACIA_REQUIRE_GPU".to_string(), "1".to_string()),
            ("ACACIA_GPU_TEST_ADAPTER".to_string(), adapter.to_string()),
        ]),
        optional,
        ..PlanStep::default()
    };

    let merged = merge_environment(&[step("breadth.vfx", "hardware", false), step("gpu.vfx", "any", false)]).unwrap();
    assert_eq!(merged["ACACIA_GPU_TEST_ADAPTER"], "hardware");

    let merged = merge_environment(&[step("gpu.vfx", "any", false), step("breadth.vfx", "hardware", false)]).unwrap();
    assert_eq!(merged["ACACIA_GPU_TEST_ADAPTER"], "hardware");

    let merged = merge_environment(&[step("gpu.decode", "any", false), step("gpu.av1", "hardware", true)]).unwrap();
    assert_eq!(merged["ACACIA_GPU_TEST_ADAPTER"], "any");

    let merged = merge_environment(&[step("gpu.av1", "hardware", true), step("gpu.decode", "any", false)]).unwrap();
    assert_eq!(merged["ACACIA_GPU_TEST_ADAPTER"], "any");

    let merged = merge_environment(&[step("gpu.sw", "software", false), step("gpu.any", "any", false)]).unwrap();
    assert_eq!(merged["ACACIA_GPU_TEST_ADAPTER"], "software");

    let error = merge_environment(&[step("gpu.hw", "hardware", false), step("gpu.sw", "software", false)]).unwrap_err();
    assert!(error.contains("ACACIA_GPU_TEST_ADAPTER"), "{error}");
    assert!(error.contains("gpu.hw") && error.contains("gpu.sw"), "{error}");
}

#[test]
fn package_gpu_distinguishes_packages_with_and_without_gpu_tier_steps() {
    let plan_json = br#"{
        "steps": [
            {"id": "breadth.with-gpu", "tiers": ["any"], "kind": "libtest", "group": "with-gpu[default]"},
            {"id": "gpu.with-gpu-pass", "tiers": ["gpu", "host"], "kind": "libtest", "group": "with-gpu[default]"},
            {"id": "breadth.no-gpu-step", "tiers": ["any"], "kind": "libtest", "group": "no-gpu-step[default]"},
            {"id": "gpu.named-only", "tiers": ["gpu", "host"], "kind": "libtest", "group": "named-only[default]"}
        ],
        "left_out": []
    }"#;
    let adapter = "'RX 9070 XT' on Vulkan, driver 1, class Discrete";
    let gpu_entry = ledger::Entry {
        package: "no-gpu-step".to_string(),
        mutant: "src/lib.rs:1:1: replace f with ()".to_string(),
        category: Category::Gpu,
        reason: "needs GPU".to_string(),
    };
    let equiv_entry = ledger::Entry {
        package: "no-gpu-step".to_string(),
        mutant: "src/lib.rs:2:1: replace g with ()".to_string(),
        category: Category::Equivalent,
        reason: "equivalent".to_string(),
    };

    let with_gpu = Gate::from_plan(
        parse_plan(plan_json).unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Available(adapter.to_string()),
    );
    assert_eq!(
        with_gpu.package_gpu(&["with-gpu".to_string()], &[&gpu_entry]),
        PackageGpu::Ran {
            adapter: adapter.to_string(),
            steps: vec!["gpu.with-gpu-pass".to_string()],
        }
    );
    assert_eq!(
        with_gpu.package_gpu(&["no-gpu-step".to_string()], &[&gpu_entry]),
        PackageGpu::NoneForPackage {
            adapter: adapter.to_string(),
            has_gpu_entries: true,
        }
    );
    assert_eq!(
        with_gpu.package_gpu(&["no-gpu-step".to_string()], &[&equiv_entry]),
        PackageGpu::NoneForPackage {
            adapter: adapter.to_string(),
            has_gpu_entries: false,
        }
    );
    assert_eq!(
        with_gpu.package_gpu(&["named-only".to_string()], &[]),
        PackageGpu::Ran {
            adapter: adapter.to_string(),
            steps: vec!["gpu.named-only".to_string()],
        }
    );

    let without_gpu = Gate::from_plan(
        parse_plan(plan_json).unwrap(),
        vec!["host".to_string()],
        vec!["web".to_string()],
        profile(),
        GpuStatus::Unavailable,
    );
    assert!(without_gpu.gpu_steps_for(&["with-gpu".to_string()]).is_empty());
    assert!(without_gpu.gpu_steps_for(&["named-only".to_string()]).is_empty());
    assert_eq!(
        without_gpu.package_gpu(&["with-gpu".to_string()], &[&gpu_entry]),
        PackageGpu::NoHostGpu
    );
    assert_eq!(
        without_gpu.package_gpu(&["named-only".to_string()], &[&gpu_entry]),
        PackageGpu::NoHostGpu
    );
}
