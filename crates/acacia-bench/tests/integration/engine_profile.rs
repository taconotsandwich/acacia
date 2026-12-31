use std::{fs, path::Path, process::Output};

fn invoke(root: &Path, home: &Path, args: &[&str]) -> Output {
    super::command_help::benchmark_command()
        .current_dir(root)
        .env("ACACIA_BENCH_HOME", home)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn cli_passes_engine_profile_through_build_run_and_compare_refusal() {
    let workspace = tempfile::tempdir().unwrap();
    let storage = tempfile::tempdir().unwrap();
    let root = workspace.path();
    let home = storage.path();

    fs::create_dir_all(root.join("crates/acacia-play-child/examples")).unwrap();
    fs::create_dir_all(root.join("crates/acacia-play-child/src")).unwrap();
    fs::create_dir_all(root.join("crates/acacia-engine-packages/profiles/editor")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = '3'\nmembers = ['crates/acacia-play-child']\n",
    )
    .unwrap();
    fs::write(root.join(".gitignore"), "target/\n").unwrap();
    assert!(
        std::process::Command::new("git")
            .args(["init", "--quiet"])
            .arg(root)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .status()
            .unwrap()
            .success()
    );
    fs::write(
        root.join("crates/acacia-play-child/Cargo.toml"),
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
"#,
    )
    .unwrap();
    fs::write(root.join("crates/acacia-play-child/src/lib.rs"), "").unwrap();
    fs::write(
        root.join("crates/acacia-play-child/examples/play_pacing.rs"),
        r#"
#[cfg(feature = "forbidden-default")]
compile_error!("default features leaked");
macro_rules! json {
    ({ "case": $case:literal, "metric": $metric:literal, "value": $value:expr }) => {
        format!(
            "{{\"case\":\"{}\",\"metric\":\"{}\",\"value\":{}}}\n",
            $case, $metric, $value
        )
    };
}
fn main() {
    let out = std::env::var_os("ACACIA_BENCH_OUTPUT").unwrap();
    let value = if cfg!(feature = "editor-package-acacia-audio") { 2 } else { 1 };
    let line = json!({ "case": "play.pacing", "metric": "count", "value": value });
    std::fs::write(out, line).unwrap();
}
"#,
    )
    .unwrap();
    fs::write(
        root.join("Cargo.lock"),
        "version = 4\n[[package]]\nname = 'acacia-play-child'\nversion = '0.1.0'\n",
    )
    .unwrap();
    fs::write(
        root.join("crates/acacia-engine-packages/profiles/editor/core.toml"),
        format!(
            "schema = {}\nid = \"core\"\nname = \"Core\"\npackages = []\n",
            acacia_engine_packages::EDITOR_BUILD_PROFILE_SCHEMA
        ),
    )
    .unwrap();
    fs::write(
        root.join("benchmarks.toml"),
        crate::test_support::registry_text(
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
"#,
        )
        .unwrap(),
    )
    .unwrap();

    let run_core = invoke(root, home, &["run", "play-pacing", "--repeat=1"]);
    assert_eq!(
        run_core.status.code(),
        Some(0),
        "{}\n{}",
        String::from_utf8_lossy(&run_core.stdout),
        String::from_utf8_lossy(&run_core.stderr)
    );
    let set_baseline = invoke(
        root,
        home,
        &[
            "compare",
            "play-pacing",
            "--baseline",
            "local",
            "--set-baseline",
            "--reason",
            "Default target features",
        ],
    );
    assert_eq!(set_baseline.status.code(), Some(0));

    let run_audio = invoke(
        root,
        home,
        &["run", "play-pacing", "--engine-profile", "acacia-audio", "--repeat=1"],
    );
    assert_eq!(
        run_audio.status.code(),
        Some(0),
        "{}\n{}",
        String::from_utf8_lossy(&run_audio.stdout),
        String::from_utf8_lossy(&run_audio.stderr)
    );
    let compare_cross = invoke(root, home, &["compare", "play-pacing", "--baseline", "local"]);
    assert_eq!(compare_cross.status.code(), Some(3));
    let stdout = String::from_utf8_lossy(&compare_cross.stdout);
    assert!(stdout.contains("INCONCLUSIVE play.pacing"), "{stdout}");
    assert!(stdout.contains("tool.play-pacing.engine-packages"), "{stdout}");

    let run_under_check = |enabled: &str, args: &[&str]| {
        super::command_help::benchmark_command()
            .current_dir(root)
            .env("ACACIA_BENCH_HOME", home)
            .env("ACACIA_ENGINE_PROFILE", enabled)
            .args(args)
            .output()
            .unwrap()
    };
    let compare = || invoke(root, home, &["compare", "play-pacing", "--baseline", "local"]);
    let named_profile = ["run", "play-pacing", "--engine-profile", "core", "--repeat=1"];
    assert_eq!(
        run_under_check("acacia-core,acacia-audio", &named_profile)
            .status
            .code(),
        Some(0)
    );
    assert_eq!(compare().status.code(), Some(0));
    let checked_profile = ["run", "play-pacing", "--repeat=1"];
    assert_eq!(run_under_check("acacia-core", &checked_profile).status.code(), Some(0));
    assert_eq!(compare().status.code(), Some(0));
    assert_eq!(
        run_under_check("acacia-core,acacia-audio", &checked_profile)
            .status
            .code(),
        Some(0)
    );
    let compare_check = compare();
    assert_eq!(compare_check.status.code(), Some(3));
    let stdout = String::from_utf8_lossy(&compare_check.stdout);
    assert!(stdout.contains("tool.play-pacing.engine-packages"), "{stdout}");

    let bad_profile = invoke(root, home, &["build", "play-pacing", "--engine-profile", "unknown"]);
    assert_eq!(bad_profile.status.code(), Some(1));
}
