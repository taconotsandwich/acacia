use super::*;
use crate::bench::prepare::build_at;
use acacia_bench::registry::{BenchmarkRegistry, BenchmarkSelection};
use std::{collections::BTreeMap, fs, process::Command};

fn workspace_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn write_file(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

/// A selection of exactly the packages `target` requires.
fn covering(target: &BenchmarkTarget) -> SelectedEngineProfile {
    let context = scoped_host_context(target).unwrap();
    SelectedEngineProfile {
        selector: target.id.clone(),
        default: false,
        packages: target_required_packages(target, context).unwrap(),
    }
}

#[test]
fn requested_profile_resolves_bundled_comma_list_and_toml_paths() {
    let root = workspace_root();
    let default = resolve_requested(&root, None).unwrap();
    assert_eq!(default.selector, "core");
    assert!(default.default);
    assert_eq!(default.packages.enabled(), ["acacia-core"]);
    // The default is compiled in: a checkout without profile files has it.
    let bare = tempfile::tempdir().unwrap();
    assert_eq!(resolve_requested(bare.path(), None).unwrap(), default);

    let core = resolve_requested(&root, Some("core")).unwrap();
    assert_eq!(core.selector, "core");
    assert!(!core.default);
    assert_eq!(core.packages.enabled(), ["acacia-core"]);

    let custom = resolve_requested(&root, Some("acacia-audio,acacia-rendering2d")).unwrap();
    assert_eq!(
        custom.packages.enabled(),
        ["acacia-audio", "acacia-core", "acacia-rendering", "acacia-rendering2d"]
    );

    let directory = tempfile::tempdir().unwrap();
    let profile_path = directory.path().join("custom.toml");
    write_file(
        &profile_path,
        &format!(
            "schema = {}\nid = \"custom\"\nname = \"Custom\"\npackages = [\"acacia-rendering2d\"]\n",
            acacia_engine_packages::EDITOR_BUILD_PROFILE_SCHEMA
        ),
    );
    let from_file = resolve_requested(&root, Some(profile_path.to_str().unwrap())).unwrap();
    assert_eq!(
        from_file.packages.enabled(),
        ["acacia-core", "acacia-rendering", "acacia-rendering2d"]
    );

    assert!(resolve_requested(&root, Some("no-such-profile")).is_err());
}

#[test]
fn non_scoped_and_non_default_scoped_crates_do_not_get_engine_profiles() {
    let root = workspace_root();
    let registry = BenchmarkRegistry::load(&root).unwrap();
    let ecs = &registry.targets["ecs-core"];
    let default = resolve_requested(&root, None).unwrap();
    let selected = resolve_requested(&root, Some("2d")).unwrap();
    for id in ["ecs-core", "render2d-sprite-prep", "particle-draw-prep"] {
        let target = &registry.targets[id];
        assert_eq!(resolve_target(target, &default), None, "{id}");
        assert_eq!(resolve_target(target, &selected), None, "{id}");
    }

    for crate_name in ["acacia-runtime", "acacia-script-cs", "acacia"] {
        let mut target = ecs.clone();
        target.package = Some(crate_name.to_owned());
        target.features.clear();
        target.package_features.clear();
        assert_eq!(resolve_target(&target, &default), None, "{crate_name}");
        assert_eq!(resolve_target(&target, &selected), None, "{crate_name}");
    }

    let args = cargo_feature_args(ecs, None);
    assert!(!args.no_default_features);
    assert_eq!(args.features, super::super::cargo_features(ecs));

    let pass_costs = &registry.targets["render-pass-costs"];
    assert_eq!(resolve_target(pass_costs, &default), None);
    assert_eq!(resolve_target(pass_costs, &selected), None);
    let pass_args = cargo_feature_args(pass_costs, None);
    assert!(!pass_args.no_default_features);
    assert_eq!(pass_args.features, super::super::cargo_features(pass_costs));
}

#[test]
fn scoped_targets_require_their_own_packages_and_expand_local_features() {
    let root = workspace_root();
    let registry = BenchmarkRegistry::load(&root).unwrap();

    let tearoff = &registry.targets["editor-tearoff-latency"];
    let tearoff_profile = resolve_target(tearoff, &covering(tearoff)).unwrap();
    assert_eq!(tearoff_profile.context, CargoFeatureContext::EditorApp);
    assert_eq!(
        tearoff_profile.packages.enabled(),
        [
            "acacia-core",
            "acacia-editor",
            "acacia-input",
            "acacia-rendering",
            "acacia-script-rs",
            "acacia-ui",
            "acacia-window"
        ]
    );

    let network = &registry.targets["network-workloads"];
    let network_profile = resolve_target(network, &covering(network)).unwrap();
    assert_eq!(network_profile.context, CargoFeatureContext::Cli);
    assert_eq!(network_profile.packages.enabled(), ["acacia-core", "acacia-rendering"]);
    let network_args = cargo_feature_args(network, Some(&network_profile));
    assert!(network_args.no_default_features);
    assert_eq!(
        network_args.features,
        ["build", "run", "test", "acacia-core", "acacia-rendering"]
    );

    let video = &registry.targets["video-packaged-player"];
    let video_profile = resolve_target(video, &covering(video)).unwrap();
    assert_eq!(video_profile.context, CargoFeatureContext::TestRunner);
    assert_eq!(
        video_profile.packages.enabled(),
        [
            "acacia-audio",
            "acacia-core",
            "acacia-input",
            "acacia-rendering",
            "acacia-script-rs",
            "acacia-ui",
            "acacia-video",
            "acacia-window",
        ]
    );
    let video_args = cargo_feature_args(video, Some(&video_profile));
    assert!(video_args.no_default_features);
    assert_eq!(
        video_args.features,
        [
            "build",
            "acacia-audio",
            "acacia-core",
            "acacia-input",
            "acacia-rendering",
            "acacia-ui",
            "acacia-video",
            "acacia-window",
            "scripting-rs",
        ]
    );

    let tearoff_cpu = &registry.targets["editor-tearoff-cpu"];
    let tearoff_cpu_profile = resolve_target(tearoff_cpu, &covering(tearoff_cpu)).unwrap();
    let tearoff_cpu_args = cargo_feature_args(tearoff_cpu, Some(&tearoff_cpu_profile));
    assert!(tearoff_cpu_args.no_default_features);
    assert_eq!(
        tearoff_cpu_args.features,
        [
            "editor-package-acacia-editor",
            "editor-package-acacia-input",
            "editor-package-acacia-rendering",
            "editor-package-acacia-ui",
            "editor-package-acacia-window",
            "benchmarks",
            "acacia-benchmark-support/callgrind",
        ]
    );
}

#[test]
fn selected_profile_must_cover_every_package_required_by_a_scoped_target() {
    let root = workspace_root();
    let registry = BenchmarkRegistry::load(&root).unwrap();

    let core = resolve_requested(&root, Some("core")).unwrap();
    let tearoff = &registry.targets["editor-tearoff-latency"];
    let reason = missing_packages(tearoff, &core).unwrap().unwrap();
    assert!(reason.contains("engine profile 'core' lacks"), "{reason}");
    for missing in [
        "acacia-editor",
        "acacia-input",
        "acacia-rendering",
        "acacia-ui",
        "acacia-window",
    ] {
        assert!(reason.contains(missing), "{missing}: {reason}");
    }
    assert!(!reason.contains("acacia-core"), "{reason}");
    // With no --engine-profile the target runs at the default and names it.
    let default = resolve_requested(&root, None).unwrap();
    assert_eq!(
        missing_packages(tearoff, &default).unwrap().unwrap(),
        reason.replace("'core'", "'core' (default)")
    );

    let two_d = resolve_requested(&root, Some("2d")).unwrap();
    let video = &registry.targets["video-packaged-player"];
    let reason = missing_packages(video, &two_d).unwrap().unwrap();
    assert!(reason.contains("acacia-video"), "{reason}");
    assert!(!reason.contains("acacia-rendering"), "{reason}");

    let full = resolve_requested(&root, Some("full")).unwrap();
    assert_eq!(missing_packages(video, &full).unwrap(), None);
    let scoped = resolve_target(video, &full).unwrap();
    assert_eq!(scoped.packages, full.packages);

    let play = &registry.targets["play-pacing"];
    assert_eq!(missing_packages(play, &two_d).unwrap(), None);
    let ecs = &registry.targets["ecs-core"];
    assert_eq!(missing_packages(ecs, &core).unwrap(), None);
    let scoped_play = resolve_target(play, &two_d).unwrap();
    assert_eq!(scoped_play.packages, two_d.packages);
    let play_args = cargo_feature_args(play, Some(&scoped_play));
    assert!(play_args.no_default_features);
    assert!(play_args.features.contains(&"play-backend".to_owned()));
    assert!(play_args.features.contains(&"gamepad".to_owned()));
    assert!(play_args.features.contains(&"input-maps".to_owned()));
    assert!(play_args.features.contains(&"node-references".to_owned()));
    assert!(play_args.features.contains(&"benchmarks".to_owned()));
    assert!(
        play_args
            .features
            .contains(&"editor-package-acacia-rendering2d".to_owned())
    );
}

#[test]
fn build_at_scopes_host_features_separates_caches_and_fingerprints_packages() {
    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path();
    let status = Command::new("git")
        .args(["init", "--quiet"])
        .arg(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .status()
        .unwrap();
    assert!(status.success());
    write_file(&root.join(".gitignore"), "target/\n");
    write_file(
        &root.join("Cargo.toml"),
        "[workspace]\nresolver = '3'\nmembers = ['crates/acacia-play-child', 'crates/acacia-ecs']\n",
    );
    write_file(
        &root.join("crates/acacia-play-child/Cargo.toml"),
        r#"[package]
name = "acacia-play-child"
version = "0.1.0"
edition = "2024"

[features]
default = [
    "play-backend",
    "gamepad",
    "input-maps",
    "node-references",
    "forbidden-default",
    "editor-package-acacia-audio",
]
play-backend = []
gamepad = []
input-maps = []
node-references = []
forbidden-default = []
benchmarks = ["play-backend"]
editor-package-acacia-audio = []

[[example]]
name = "play-pacing"
path = "examples/play_pacing.rs"
required-features = ["benchmarks"]

[[example]]
name = "audio-only"
path = "examples/audio_only.rs"
required-features = ["editor-package-acacia-audio"]
"#,
    );
    write_file(&root.join("crates/acacia-play-child/src/lib.rs"), "");
    write_file(
        &root.join("crates/acacia-play-child/examples/play_pacing.rs"),
        r#"
#[cfg(feature = "forbidden-default")]
compile_error!("default features must not be enabled for scoped host targets");
#[cfg(not(feature = "play-backend"))]
compile_error!("play-backend base feature must be enabled");
#[cfg(not(feature = "benchmarks"))]
compile_error!("target required-features must be enabled");
fn main() {
    println!("audio={}", cfg!(feature = "editor-package-acacia-audio"));
}
"#,
    );
    write_file(
        &root.join("crates/acacia-play-child/examples/audio_only.rs"),
        "fn main() {}\n",
    );
    write_file(
        &root.join("crates/acacia-ecs/Cargo.toml"),
        r#"[package]
name = "acacia-ecs"
version = "0.1.0"
edition = "2024"

[features]
default = ["required-default"]
required-default = []

[[example]]
name = "plain"
path = "examples/plain.rs"
"#,
    );
    write_file(&root.join("crates/acacia-ecs/src/lib.rs"), "");
    write_file(
        &root.join("crates/acacia-ecs/examples/plain.rs"),
        r#"
#[cfg(not(feature = "required-default"))]
compile_error!("non-scoped targets must keep their default features");
fn main() {}
"#,
    );
    write_file(
        &root.join("Cargo.lock"),
        "version = 4\n\
         [[package]]\nname = 'acacia-ecs'\nversion = '0.1.0'\n\
         [[package]]\nname = 'acacia-play-child'\nversion = '0.1.0'\n",
    );
    write_file(
        &root.join("crates/acacia-engine-packages/profiles/editor/core.toml"),
        &format!(
            "schema = {}\nid = \"core\"\nname = \"Core\"\npackages = []\n",
            acacia_engine_packages::EDITOR_BUILD_PROFILE_SCHEMA
        ),
    );
    write_file(
        &root.join("benchmarks.toml"),
        &crate::test_support::registry_text(
            r#"sets = ["editor"]
[metrics.count]
meaning = "counter"
scale = 1.0
unit = "count"
direction = "lower"
relative_threshold = 0.0
[[targets]]
id = "play-pacing"
sets = ["editor"]
runner = "cargo-example"
package = "acacia-play-child"
example = "play-pacing"
cases = ["play.pacing"]
metric = "count"
[[targets]]
id = "audio-required"
sets = ["editor"]
runner = "cargo-example"
package = "acacia-play-child"
example = "audio-only"
cases = ["play.audio"]
metric = "count"
[[targets]]
id = "ecs-plain"
sets = ["editor"]
runner = "cargo-example"
package = "acacia-ecs"
example = "plain"
cases = ["ecs.plain"]
metric = "count"
"#,
        )
        .unwrap(),
    );

    let registry = BenchmarkRegistry::load(root).unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(temporary.path());

    let pacing_and_plain = BenchmarkSelection {
        targets: vec![
            registry.targets["play-pacing"].clone(),
            registry.targets["ecs-plain"].clone(),
        ],
        capabilities: BTreeMap::new(),
        fixtures: BTreeMap::new(),
    };
    let default_artifact = build_at(root, &pacing_and_plain, "default-check", None, &home).unwrap();
    assert!(
        !default_artifact.programs[0]
            .environment
            .contains_key("ACACIA_BENCH_PREPARATION_FAILED")
    );
    assert!(
        !default_artifact.programs[1]
            .environment
            .contains_key("ACACIA_BENCH_PREPARATION_FAILED")
    );
    assert_eq!(
        default_artifact
            .fingerprint
            .get("tool.play-pacing.engine-packages")
            .map(String::as_str),
        Some("acacia-core")
    );
    assert!(
        !default_artifact
            .fingerprint
            .contains_key("tool.ecs-plain.engine-packages")
    );
    let default_output = Command::new(&default_artifact.programs[0].executable).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&default_output.stdout).trim(), "audio=false");

    let audio_artifact = build_at(root, &pacing_and_plain, "audio-check", Some("acacia-audio"), &home).unwrap();
    assert_ne!(audio_artifact.id, default_artifact.id);
    assert_eq!(
        audio_artifact
            .fingerprint
            .get("tool.play-pacing.engine-packages")
            .map(String::as_str),
        Some("acacia-audio,acacia-core")
    );
    assert!(
        !audio_artifact
            .fingerprint
            .contains_key("tool.ecs-plain.engine-packages")
    );
    let audio_output = Command::new(&audio_artifact.programs[0].executable).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&audio_output.stdout).trim(), "audio=true");

    let audio_and_plain = BenchmarkSelection {
        targets: vec![
            registry.targets["audio-required"].clone(),
            registry.targets["ecs-plain"].clone(),
        ],
        capabilities: BTreeMap::new(),
        fixtures: BTreeMap::new(),
    };
    for (name, selector, profile) in [
        ("lacking", Some("core"), "engine profile 'core' lacks"),
        ("lacking-default", None, "engine profile 'core' (default) lacks"),
    ] {
        let artifact = build_at(root, &audio_and_plain, name, selector, &home).unwrap();
        for program in &artifact.programs {
            assert!(!program.environment.contains_key("ACACIA_BENCH_PREPARATION_FAILED"));
            let reason = program.environment.get("ACACIA_BENCH_UNAVAILABLE");
            if program.target == "ecs-plain" {
                assert!(reason.is_none());
                assert!(program.executable.is_file());
                continue;
            }
            let reason = reason.unwrap().to_string();
            assert!(reason.contains(profile), "{reason}");
            assert!(reason.contains("acacia-audio"), "{reason}");
        }
        assert!(!artifact.fingerprint.contains_key("tool.audio-required.engine-packages"));
    }

    let covered = registry.select("audio-required").unwrap();
    let artifact = build_at(root, &covered, "covered", Some("acacia-audio"), &home).unwrap();
    assert!(artifact.programs[0].executable.is_file());
}
