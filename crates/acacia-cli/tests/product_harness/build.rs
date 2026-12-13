use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const RUNTIME_BUILD_RECEIPT: &str = "runtime-build.toml";
const CLI_TARGET_DIR: &str = "target/acacia-dev/backend-conformance-cli";

pub(super) struct CargoLockSnapshot {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl CargoLockSnapshot {
    pub(super) fn capture(workspace: &Path) -> Self {
        let path = workspace.join("Cargo.lock");
        let bytes = fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        Self { path, bytes }
    }

    pub(super) fn assert_unchanged(&self) {
        let current = fs::read(&self.path).unwrap_or_else(|error| panic!("read {}: {error}", self.path.display()));
        assert!(
            current == self.bytes,
            "backend conformance changed {}",
            self.path.display()
        );
    }
}

#[derive(Debug)]
struct RuntimeBuildInput {
    version: u32,
    default_features: bool,
    cargo_features: Option<String>,
}

pub(super) fn build_cli(workspace: &Path, cargo_lock: &CargoLockSnapshot) {
    stage_host_binary(
        workspace,
        cargo_lock,
        "Acacia CLI",
        &["-p", "acacia-cli", "--features", "build"],
        "acacia",
    );
    // A product build prepares its imports in a worker process the CLI resolves
    // only as a sibling of the running host executable, so the worker is
    // compiled into the same staged directory the CLI is compiled into.
    stage_host_binary(
        workspace,
        cargo_lock,
        "import worker",
        &[
            "-p",
            "acacia-import",
            "--bin",
            "acacia-import-worker",
            "--features",
            "import-worker",
        ],
        "acacia-import-worker",
    );
}

// The staged binaries are executed by this test, so they must be host-native in
// a directory this file dictates: an inherited CARGO_BUILD_TARGET would both pin
// the compile to a triple the test never chose and add a triple component to
// the artifact path.
fn stage_host_binary(workspace: &Path, cargo_lock: &CargoLockSnapshot, label: &str, selection: &[&str], binary: &str) {
    let status = Command::new("cargo")
        .current_dir(workspace)
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--locked"])
        .args(selection)
        .arg("--target-dir")
        .arg(workspace.join(CLI_TARGET_DIR))
        .status()
        .unwrap_or_else(|error| panic!("build {label}: {error}"));
    cargo_lock.assert_unchanged();
    assert!(status.success(), "{label} build failed: {status}");
    let staged = staged_binary(workspace, binary);
    assert!(
        staged.is_file(),
        "{label} build produced no binary at {}",
        staged.display()
    );
}

fn staged_binary(workspace: &Path, binary: &str) -> PathBuf {
    workspace.join(CLI_TARGET_DIR).join("debug").join(binary)
}

pub(super) fn build_product(workspace: &Path, project: &Path, server: bool, cargo_lock: &CargoLockSnapshot) {
    let cli = staged_binary(workspace, "acacia");
    let temporary = tempfile::tempdir_in(project).expect("compiler temporary directory");
    let mut command = Command::new(&cli);
    // The CLI compiles the host runtime into the workspace target directory and
    // resolves the artifact in the host-default layout, so it cannot inherit a
    // CARGO_BUILD_TARGET that moves the output under a triple.
    command
        .current_dir(workspace)
        .env("TMPDIR", temporary.path())
        .env_remove("CARGO_BUILD_TARGET")
        .arg("build")
        .arg("--project")
        .arg(project)
        .args(["--target", "linux"]);
    if server {
        command.arg("--server");
    }
    let status = command
        .status()
        .unwrap_or_else(|error| panic!("run {}: {error}", cli.display()));
    cargo_lock.assert_unchanged();
    assert!(
        status.success(),
        "{} product build failed: {status}",
        if server { "server" } else { "client" }
    );
}

pub(super) fn assert_dependency_slices(
    workspace: &Path,
    client_build: &Path,
    server_build: &Path,
    cargo_lock: &CargoLockSnapshot,
) {
    let client_input = runtime_build_input(client_build);
    let server_input = runtime_build_input(server_build);
    assert_eq!(
        client_input.version, server_input.version,
        "client and server runtime receipts use different formats"
    );
    assert!(
        !runtime_feature_enabled(&client_input, "server"),
        "client runtime build receipt enabled the server feature: {client_input:?}"
    );
    assert!(
        runtime_feature_enabled(&server_input, "server"),
        "server runtime build receipt lacks the server feature: {server_input:?}"
    );

    // `acacia-gpu` rather than the backend crate under it: which RHI a client
    // links is now a property of the target and the `wgpu` feature -- Metal on
    // macOS, Vulkan on Linux and Windows, wgpu elsewhere -- so naming any one
    // of them here would assert the backend choice rather than the thing this
    // test is about, which is that presentation is in the client slice and out
    // of the server one.
    const PRESENTATION: [&str; 4] = ["winit", "acacia-gpu", "acacia-render", "acacia-window"];

    let client = cargo_tree(workspace, &client_input, cargo_lock);
    assert!(!tree_has_package(&client, "hyper"), "client tree contains Hyper");
    for package in PRESENTATION {
        assert!(
            tree_has_package(&client, package),
            "client tree lacks presentation package {package}"
        );
    }

    let server = cargo_tree(workspace, &server_input, cargo_lock);
    assert!(tree_has_package(&server, "hyper"), "server tree lacks Hyper");
    for package in PRESENTATION {
        assert!(
            !tree_has_package(&server, package),
            "server tree contains presentation package {package}"
        );
    }
}

fn runtime_build_input(build_dir: &Path) -> RuntimeBuildInput {
    let path = build_dir.join(RUNTIME_BUILD_RECEIPT);
    let encoded = fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let receipt =
        toml::from_str::<toml::Value>(&encoded).unwrap_or_else(|error| panic!("parse {}: {error}", path.display()));
    let table = receipt
        .as_table()
        .unwrap_or_else(|| panic!("{} must contain a TOML table", path.display()));
    let version = table
        .get("version")
        .and_then(toml::Value::as_integer)
        .and_then(|version| u32::try_from(version).ok())
        .unwrap_or_else(|| panic!("{} must contain a u32 receipt version", path.display()));
    assert_eq!(
        table.get("package").and_then(toml::Value::as_str),
        Some("acacia-runtime"),
        "unexpected runtime package in {}",
        path.display()
    );
    assert_eq!(
        table.get("subcommand").and_then(toml::Value::as_str),
        Some("build"),
        "Linux product runtime must be built by cargo build in {}",
        path.display()
    );
    assert_eq!(
        table.get("locked").and_then(toml::Value::as_bool),
        Some(true),
        "runtime build was not locked in {}",
        path.display()
    );
    let default_features = table
        .get("default_features")
        .and_then(toml::Value::as_bool)
        .unwrap_or_else(|| panic!("default_features is missing from {}", path.display()));
    let cargo_features = table.get("cargo_features").map(|value| {
        let features = value
            .as_str()
            .unwrap_or_else(|| panic!("cargo_features must be a string in {}", path.display()));
        assert!(
            !features.is_empty(),
            "cargo_features cannot be empty in {}",
            path.display()
        );
        features.to_string()
    });
    RuntimeBuildInput {
        version,
        default_features,
        cargo_features,
    }
}

fn runtime_feature_enabled(input: &RuntimeBuildInput, expected: &str) -> bool {
    input
        .cargo_features
        .as_deref()
        .is_some_and(|features| features.split(',').any(|feature| feature == expected))
}

fn cargo_tree(workspace: &Path, input: &RuntimeBuildInput, cargo_lock: &CargoLockSnapshot) -> String {
    let mut command = Command::new("cargo");
    command.current_dir(workspace).args([
        "tree",
        "--locked",
        "-p",
        "acacia-runtime",
        "--edges",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}",
    ]);
    if !input.default_features {
        command.arg("--no-default-features");
    }
    if let Some(features) = input.cargo_features.as_deref() {
        command.arg("--features").arg(features);
    }
    let output = command.output().expect("inspect runtime dependency tree");
    cargo_lock.assert_unchanged();
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("cargo tree output is UTF-8")
}

fn tree_has_package(tree: &str, package: &str) -> bool {
    tree.lines().any(|line| {
        line.strip_prefix(package)
            .is_some_and(|suffix| suffix.starts_with(' ') || suffix.starts_with(" v"))
    })
}
