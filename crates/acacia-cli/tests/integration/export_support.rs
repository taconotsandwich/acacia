use std::{
    ffi::OsString,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    time::{Duration, Instant},
};

use toml::Value;

use super::{process::ProcessGuard, support};

const SAMPLE_PROJECT: &str = "sample-2d-minimal";
const BUILD_TIMEOUT: Duration = Duration::from_secs(900);
const BUILD_LOG_READ_INTERVAL: Duration = Duration::from_millis(100);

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
        assert_eq!(current, self.bytes, "export test modified {}", self.path.display());
    }
}

/// Copy `samples/sample-2d-minimal` into an isolated staging directory and append
/// target window/platform engine packages in the copied manifest.
pub(super) fn stage_sample_2d(staging_name: &str, extra_packages: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let staged = support::staging_directory(staging_name);
    let source = support::workspace_root().join("samples").join(SAMPLE_PROJECT);
    let project = staged.path().join(SAMPLE_PROJECT);
    support::copy_dir_recursive(&source, &project);

    let manifest_path = acacia_project::manifest::find_project_manifest(std::path::Path::new(&project)).unwrap();
    let manifest_source =
        fs::read_to_string(&manifest_path).unwrap_or_else(|error| panic!("read {}: {error}", manifest_path.display()));
    let mut manifest: Value =
        toml::from_str(&manifest_source).unwrap_or_else(|error| panic!("parse {}: {error}", manifest_path.display()));
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .expect("[engine.packages].enabled array in sample manifest");
    for package in extra_packages {
        if !enabled.iter().any(|entry| entry.as_str() == Some(*package)) {
            enabled.push(Value::String((*package).to_owned()));
        }
    }
    fs::write(
        &manifest_path,
        toml::to_string_pretty(&manifest).expect("serialize staged manifest"),
    )
    .unwrap_or_else(|error| panic!("write {}: {error}", manifest_path.display()));

    (staged, project)
}

/// Stage a project with an embedded Rust script (`game_scripts::Ticker`) and a
/// 2D camera, enabling `extra_packages` alongside `acacia-script-rs`.
pub(super) fn stage_rust_script_project(
    staging_name: &str,
    project_name: &str,
    extra_packages: &[&str],
    acacia_features: &[&str],
    script_source: &str,
    player_settings: Option<&str>,
) -> (tempfile::TempDir, PathBuf) {
    let staged = support::staging_directory(staging_name);
    let source = support::workspace_root().join("samples/sample-rust-minimal");
    let project = staged.path().join(project_name);
    support::copy_dir_recursive(&source, &project);

    let old_manifest = project.join("sample-rust-minimal.acaprj");
    let manifest_path = project.join(format!("{project_name}.acaprj"));
    if old_manifest != manifest_path {
        fs::rename(&old_manifest, &manifest_path).expect("rename staged project manifest");
    }
    let manifest_source =
        fs::read_to_string(&manifest_path).unwrap_or_else(|error| panic!("read {}: {error}", manifest_path.display()));
    let mut manifest: Value =
        toml::from_str(&manifest_source).unwrap_or_else(|error| panic!("parse {}: {error}", manifest_path.display()));
    let enabled = manifest["engine"]["packages"]["enabled"]
        .as_array_mut()
        .expect("[engine.packages].enabled array in staged rust manifest");
    for package in extra_packages {
        if !enabled.iter().any(|entry| entry.as_str() == Some(*package)) {
            enabled.push(Value::String((*package).to_owned()));
        }
    }
    fs::write(
        &manifest_path,
        toml::to_string_pretty(&manifest).expect("serialize staged rust manifest"),
    )
    .unwrap_or_else(|error| panic!("write {}: {error}", manifest_path.display()));

    let acacia_path = support::workspace_root()
        .join("crates/acacia")
        .to_string_lossy()
        .replace('\\', "/");
    let features = acacia_features
        .iter()
        .map(|feature| format!("\"{feature}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let script_cargo = format!(
        "[package]\nname = \"game-scripts\"\nversion = \"0.1.0\"\nedition = \"2024\"\npublish = false\n\n\
         [lib]\ncrate-type = [\"rlib\"]\n\n\
         [dependencies]\nacacia = {{ path = \"{acacia_path}\", default-features = false, features = [{features}] }}\n\
         tracing = {{ version = \"=0.1.44\", features = [\"release_max_level_info\"] }}\n"
    );
    fs::write(project.join("assets/scripts/rust/Cargo.toml"), script_cargo).expect("write script Cargo.toml");
    fs::write(project.join("assets/scripts/rust/src/lib.rs"), script_source).expect("write script lib.rs");
    let imports_dir = project.join("imports");
    if imports_dir.exists() {
        fs::remove_dir_all(&imports_dir).expect("clear template imports cache");
    }

    let world = r#"[node_file]
id = "aeee1520-40a8-4dfc-99b0-c397a7d2789e"
name = "main"
format_version = 0

[[node]]
id = "febd67eb-aa32-4fc5-85fe-faea31130695"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "Camera"
parent = "febd67eb-aa32-4fc5-85fe-faea31130695"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Camera2D]
Zoom = 1.0
ClearColorR = 0.08
ClearColorG = 0.10
ClearColorB = 0.14
ClearColorA = 1.0
Priority = 0

[[node]]
id = "0a464e26-c011-44f1-96fa-7d801c386e1c"
name = "Ticker"
parent = "febd67eb-aa32-4fc5-85fe-faea31130695"
dimension = "general"

[node.scripts."game_scripts::Ticker"]
interval = 1.0
"#;
    fs::write(project.join("assets/worlds/main.acacia"), world).expect("write staged world");

    if let Some(settings) = player_settings {
        let settings_path = project.join("settings/player/player.acaciadata");
        fs::create_dir_all(settings_path.parent().expect("player settings parent")).expect("create player settings");
        fs::write(&settings_path, settings).expect("write player settings");
    }

    (staged, project)
}

/// Stage a minimal managed C# project with a 2D camera and a single script
/// attached to a node, isolated from the outer Cargo workspace and MSBuild
/// properties so it builds cleanly under `target/`.
pub(super) fn stage_managed_csharp_project(
    staging_name: &str,
    project_name: &str,
    assembly_name: &str,
    script_type: &str,
    packages: &[&str],
    script_source: &str,
) -> (tempfile::TempDir, PathBuf) {
    let staged = support::staging_directory(staging_name);
    let project = staged.path().join(project_name);
    fs::create_dir_all(project.join("assets/worlds")).expect("create worlds dir");
    fs::create_dir_all(project.join("assets/scripts/csharp")).expect("create csharp dir");

    fs::write(
        project.join("Cargo.toml"),
        "[workspace]\nresolver = \"3\"\nmembers = []\n",
    )
    .expect("write workspace isolation Cargo.toml");
    fs::write(project.join("Directory.Build.props"), "<Project />\n").expect("write Directory.Build.props");
    acacia_project::scaffold::write_dotnet_global_json(&project).expect("write pinned global.json");

    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let manifest = format!(
        "[project]\nversion = \"0.1.0\"\n\n\
         [engine]\nversion = \"0.1.0\"\n\n\
         [engine.packages]\nenabled = [{enabled}]\n\n\
         [build]\nstartup_world = \"assets/worlds/main.acacia\"\n\n\
         [scripting]\nentry_assembly = \"{assembly_name}\"\n"
    );
    fs::write(project.join(format!("{project_name}.acaprj")), manifest).expect("write .acaprj");

    let csproj = "<Project Sdk=\"Acacia.Sdk\">\n\
  <PropertyGroup>\n\
    <TargetFramework>net10.0</TargetFramework>\n\
    <Nullable>enable</Nullable>\n\
    <ImplicitUsings>enable</ImplicitUsings>\n\
  </PropertyGroup>\n\
</Project>\n";
    fs::write(
        project.join(format!("assets/scripts/csharp/{assembly_name}.csproj")),
        csproj,
    )
    .expect("write .csproj");
    fs::write(
        project.join(format!("assets/scripts/csharp/{script_type}.cs")),
        script_source,
    )
    .expect("write script .cs");

    let world = format!(
        r#"[node_file]
id = "aeee1520-40a8-4dfc-99b0-c397a7d2789e"
name = "main"
format_version = 0

[[node]]
id = "febd67eb-aa32-4fc5-85fe-faea31130695"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[[node]]
id = "b2f0380c-e332-437f-b66c-6d9a77e050a3"
name = "Camera"
parent = "febd67eb-aa32-4fc5-85fe-faea31130695"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

[node.components.Camera2D]
Zoom = 1.0
ClearColorR = 0.08
ClearColorG = 0.10
ClearColorB = 0.14
ClearColorA = 1.0
Priority = 0

[[node]]
id = "0a464e26-c011-44f1-96fa-7d801c386e1c"
name = "Probe"
parent = "febd67eb-aa32-4fc5-85fe-faea31130695"
dimension = "general"

[node.scripts.{script_type}]
"#
    );
    fs::write(project.join("assets/worlds/main.acacia"), world).expect("write staged world");
    (staged, project)
}

/// Copy the locked `wasm-bindgen` fixture binary into the staged project's
/// build tool cache so offline Web exports reuse it without downloading.
pub(super) fn seed_locked_wasm_bindgen(project: &Path) {
    let source = PathBuf::from(
        std::env::var_os("ACACIA_WASM_BINDGEN_PATH")
            .expect("ACACIA_WASM_BINDGEN_PATH must name the pinned wasm-bindgen binary"),
    );
    let output = Command::new(&source)
        .arg("--version")
        .output()
        .unwrap_or_else(|error| panic!("run {} --version: {error}", source.display()));
    assert!(
        output.status.success(),
        "{} --version failed: {}",
        source.display(),
        output.status
    );
    let version = String::from_utf8(output.stdout)
        .expect("UTF-8 wasm-bindgen version")
        .trim()
        .strip_prefix("wasm-bindgen ")
        .expect("`wasm-bindgen <version>` output")
        .to_owned();

    let binary_name = if cfg!(windows) {
        "wasm-bindgen.exe"
    } else {
        "wasm-bindgen"
    };
    let destination = project
        .join("caches/builds/tools/wasm-bindgen")
        .join(version)
        .join("bin")
        .join(binary_name);
    fs::create_dir_all(destination.parent().expect("wasm-bindgen cache parent"))
        .expect("create wasm-bindgen cache dir");
    fs::copy(&source, &destination)
        .unwrap_or_else(|error| panic!("seed {} -> {}: {error}", source.display(), destination.display()));
}

pub(super) fn sample_project_name() -> &'static str {
    SAMPLE_PROJECT
}

pub(super) fn run_acacia_build(project: &Path, extra_args: &[&str], log_dir: &Path) -> String {
    let mut args = vec![
        OsString::from("build"),
        OsString::from("--project"),
        project.as_os_str().to_owned(),
    ];
    args.extend(extra_args.iter().map(OsString::from));

    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia"));
    // Inherited CARGO_BUILD_TARGET overrides host-default artifact resolution inside `acacia build`.
    command.env_remove("CARGO_BUILD_TARGET").args(&args);

    let mut child = ProcessGuard::spawn_command(
        command,
        Path::new(env!("CARGO_BIN_EXE_acacia")),
        project,
        log_dir,
        "acacia-build",
        &[],
    );
    let status = wait_showing_stages(&mut child, BUILD_TIMEOUT)
        .unwrap_or_else(|| panic!("acacia build timed out after {BUILD_TIMEOUT:?}\n{}", child.logs()));
    let logs = child.logs();
    assert!(status.success(), "acacia build {args:?} failed with {status}\n{logs}");
    logs
}

/// Waits for the build as [`ProcessGuard::wait_timeout`] does and writes each
/// line of its stderr log to this process's stderr as the build writes it.
/// The build names its stages there, and the step runner reads them to keep
/// the build's time out of the step's timeout; in the log file alone it would
/// see none. The write goes to stderr itself, which libtest does not capture.
pub(super) fn wait_showing_stages(child: &mut ProcessGuard, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    let mut log = fs::File::open(&child.stderr_path)
        .unwrap_or_else(|error| panic!("open {}: {error}", child.stderr_path.display()));
    let mut unwritten = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let status = child.wait_timeout(BUILD_LOG_READ_INTERVAL.min(left));
        log.read_to_end(&mut unwritten)
            .unwrap_or_else(|error| panic!("read {}: {error}", child.stderr_path.display()));
        let ended = status.is_some() || left.is_zero();
        // A line is written whole, so two builds at once never mix theirs.
        let whole = match unwritten.iter().rposition(|&byte| byte == b'\n') {
            _ if ended => unwritten.len(),
            Some(end) => end + 1,
            None => 0,
        };
        std::io::stderr()
            .lock()
            .write_all(&unwritten[..whole])
            .expect("write the build's stderr to the test's stderr");
        unwritten.drain(..whole);
        if ended {
            return status;
        }
    }
}
