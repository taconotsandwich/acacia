#[test]
fn catalog_pins_the_formatter_linter_and_source_inventory_gates() {
    let steps = crate::step_catalog::live_catalog_steps();
    let lint_ids = steps
        .iter()
        .filter(|step| {
            let args = step.args();
            match step.program() {
                "just" => matches!(args.as_slice(), ["lint", scope, ..]
                    if matches!(*scope, "fmt" | "cli" | "dev" | "editor" | "runtime")),
                "cargo" => matches!(
                    args.iter()
                        .find(|arg| !arg.starts_with(['-', '+']))
                        .copied(),
                    Some("fmt" | "clippy")
                ),
                ".config/just/android-ndk" => matches!(args.as_slice(), ["cargo", "clippy", ..]),
                _ => false,
            }
        })
        .map(|step| step.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        lint_ids,
        std::collections::BTreeSet::from([
            "fast.rustfmt",
            "fast.game-cli-clippy",
            "fast.dev-cli-clippy",
            "fast.editor-clippy",
            "isolation.video-featureless-lint",
            "isolation.video-ui-only-lint",
            "isolation.video-audio-only-lint",
            "isolation.audio-default-lint",
            "isolation.audio-2d-lint",
            "isolation.audio-3d-lint",
            "isolation.audio-ffi-lint",
            "isolation.audio-wasm-lint",
            "isolation.audio-io-android-lint",
            "isolation.audio-io-ios-lint",
            "isolation.editor-host-cli-lint",
            "isolation.editor-host-ui-lint",
            "isolation.editor-runtime-editor-only-lint",
            "isolation.editor-only-lint",
            "isolation.scripting-core-default-lint",
            "isolation.loader-no-default-lint",
            "isolation.runtime-android-lint",
            "isolation.runtime-crates-android-lint",
            "isolation.runtime-ios-lint",
            "isolation.runtime-macos-lint",
            "isolation.runtime-project-tests-lint",
            "isolation.runtime-script-ui-lint",
            "isolation.runtime-wasm-lint",
            "isolation.runtime-windows-lint",
            "quality.warnings-runtime-clean",
            "quality.warnings-editor",
        ])
    );

    for (id, expected) in [
        ("fast.source-caps", &["just", "lint", "caps"][..]),
        ("fast.unsafe-budget", &["just", "lint", "unsafe"]),
        ("fast.taffy-calc-off", &["just", "lint", "taffy"]),
        (
            "fast.complexity",
            &[
                "cargo",
                "run",
                "-p",
                "acacia-dev-check",
                "--locked",
                "--",
                "check",
                "complexity",
            ],
        ),
    ] {
        let step = steps
            .iter()
            .find(|step| step.id == id)
            .unwrap_or_else(|| panic!("missing tool-sensitive gate {id}"));
        assert_eq!(step.command, expected, "{id}");
    }
}

#[test]
fn catalog_pins_the_artifact_reset_steps() {
    let steps = crate::step_catalog::live_catalog_steps();
    let resets = steps
        .iter()
        .filter(|step| step.program() == "rm")
        .map(|step| (step.id.as_str(), step.args()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let wasm = vec![
        "-f",
        "target/acacia-dev/runtime-wasm32/wasm32-unknown-unknown/web-release/acacia_runtime.wasm",
    ];
    assert_eq!(
        resets,
        std::collections::BTreeMap::from([
            ("isolation.runtime-wasm-web-reset", wasm.clone()),
            ("isolation.runtime-wasm-scaffold-reset", wasm),
            (
                "isolation.nostd-host-desktop-reset",
                vec!["-rf", "target/acacia-dev/nostd-host/desktop"],
            ),
            (
                "isolation.nostd-host-bare-reset",
                vec!["-rf", "target/acacia-dev/nostd-host/bare"],
            ),
        ])
    );
}

#[test]
fn every_staged_host_is_a_libtest_host_of_the_coreclr_tiers() {
    let steps = crate::step_catalog::live_catalog_steps();
    let mut hosts = std::collections::BTreeSet::new();
    for step in &steps {
        let args = step.args();
        if !step.tiers.iter().any(|tier| tier == "coreclr")
            || !["acacia-editor-runtime", "acacia-play-child"]
                .iter()
                .any(|package| args.starts_with(&["test", "-p", package]))
        {
            continue;
        }
        let index = args
            .iter()
            .position(|arg| *arg == "--test")
            .unwrap_or_else(|| panic!("{} names no cargo test target", step.id));
        hosts.insert((args[2], args[index + 1]));
    }
    assert_eq!(
        hosts,
        acacia_dev_fixtures::import_artifacts::CORECLR_LIBTEST_HOSTS
            .iter()
            .flat_map(|&(package, hosts)| hosts.iter().map(move |&host| (package, host)))
            .collect::<std::collections::BTreeSet<_>>()
    );
}
