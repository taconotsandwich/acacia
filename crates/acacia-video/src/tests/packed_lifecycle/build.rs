use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const CLI_TARGET_DIR: &str = "target/acacia-video/packed-lifecycle-cli";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PackedPlatform {
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    Linux,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    MacOs,
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    Windows,
}

impl PackedPlatform {
    fn current() -> Self {
        #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
        {
            Self::Linux
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            Self::MacOs
        }
        #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
        {
            Self::Windows
        }
    }

    fn token(self) -> &'static str {
        match self {
            #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
            Self::Linux => "linux",
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Self::MacOs => "macos",
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            Self::Windows => "windows",
        }
    }

    fn rust_target(self) -> &'static str {
        match self {
            #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
            Self::Linux => "x86_64-unknown-linux-gnu",
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Self::MacOs => "aarch64-apple-darwin",
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            Self::Windows => "x86_64-pc-windows-gnu",
        }
    }

    fn engine_package(self) -> &'static str {
        match self {
            #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
            Self::Linux => "acacia-platform-linux",
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Self::MacOs => "acacia-platform-macos",
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            Self::Windows => "acacia-platform-windows",
        }
    }

    fn bundle_data_dir(self, build_dir: &Path) -> PathBuf {
        let bundle = build_dir.join("bundle/packed-video-lifecycle");
        match self {
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            Self::MacOs => bundle.with_extension("app").join("Contents/Resources/data"),
            #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
            Self::Linux => bundle.join("data"),
            #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
            Self::Windows => bundle.join("data"),
        }
    }
}

pub(super) struct BuiltPackage {
    staging: tempfile::TempDir,
    pub(super) data_dir: PathBuf,
}

impl BuiltPackage {
    pub(super) fn close(self) -> std::io::Result<()> {
        self.staging.close()
    }
}

pub(super) fn build_current_package() -> BuiltPackage {
    let platform = PackedPlatform::current();
    let selected =
        env::var("ACACIA_VIDEO_PACKED_PLATFORM").unwrap_or_else(|_| platform.token().to_owned());
    assert_eq!(
        selected,
        platform.token(),
        "packed video verify row selected {selected:?} on the {} host",
        platform.token()
    );

    let workspace = workspace_root();
    let staging = tempfile::Builder::new()
        .prefix("acacia-video-packed-lifecycle-")
        .tempdir()
        .expect("create packed video staging directory");
    let project = staging.path().join("project");
    stage_project(&project, platform);

    let cargo_lock = CargoLockSnapshot::capture(&workspace);
    stage_host_binary(
        &workspace,
        &cargo_lock,
        "Acacia CLI",
        &["-p", "acacia-cli", "--features", "build"],
        "acacia",
    );
    stage_host_binary(
        &workspace,
        &cargo_lock,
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
    build_product(&workspace, &project, platform, &cargo_lock);

    let source = project.join("assets/videos/packed.webm");
    fs::remove_file(&source)
        .unwrap_or_else(|error| panic!("remove staged source {}: {error}", source.display()));
    let build_dir = project
        .join("builds")
        .join(platform.rust_target())
        .join("dev");
    let data_dir = platform.bundle_data_dir(&build_dir);
    assert!(
        data_dir.join("catalog.bin").is_file(),
        "built product has no catalog at {}",
        data_dir.display()
    );
    cargo_lock.assert_unchanged();

    BuiltPackage { staging, data_dir }
}

fn workspace_root() -> PathBuf {
    dunce::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .expect("canonical workspace root")
}

fn stage_project(project: &Path, platform: PackedPlatform) {
    let video_dir = project.join("assets/videos");
    fs::create_dir_all(&video_dir)
        .unwrap_or_else(|error| panic!("create {}: {error}", video_dir.display()));
    acacia_project::cargo_workspace::write_default(project, &[])
        .expect("write packed video's project workspace");
    let manifest = format!(
        r#"[project]
name = "packed-video-lifecycle"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = ["acacia-video", "acacia-platform-build", "{}"]
"#,
        platform.engine_package()
    );
    let manifest_path = project.join("acacia.toml");
    fs::write(&manifest_path, manifest)
        .unwrap_or_else(|error| panic!("write {}: {error}", manifest_path.display()));

    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/decode/fixtures/stereo_audio.webm");
    let destination = video_dir.join("packed.webm");
    fs::copy(&fixture, &destination).unwrap_or_else(|error| {
        panic!(
            "copy {} to {}: {error}",
            fixture.display(),
            destination.display()
        )
    });
}

#[test]
fn staged_project_provides_the_runtime_build_profiles() {
    let staging = tempfile::tempdir().unwrap();
    stage_project(staging.path(), PackedPlatform::current());
    let profiles = acacia_project::cargo_workspace::profiles(staging.path()).unwrap();
    assert!(profiles.contains_key("dev"));
    assert!(profiles.contains_key("release"));
}

fn stage_host_binary(
    workspace: &Path,
    cargo_lock: &CargoLockSnapshot,
    label: &str,
    selection: &[&str],
    binary: &str,
) {
    let status = Command::new("cargo")
        .current_dir(workspace)
        .env_remove("CARGO_BUILD_TARGET")
        .args(["build", "--locked"])
        .args(selection)
        .arg("--target-dir")
        .arg(CLI_TARGET_DIR)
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
    workspace
        .join(CLI_TARGET_DIR)
        .join("debug")
        .join(format!("{binary}{}", env::consts::EXE_SUFFIX))
}

fn build_product(
    workspace: &Path,
    project: &Path,
    platform: PackedPlatform,
    cargo_lock: &CargoLockSnapshot,
) {
    let cli = staged_binary(workspace, "acacia");
    let status = Command::new(&cli)
        .current_dir(workspace)
        .env_remove("CARGO_BUILD_TARGET")
        .arg("build")
        .arg("--project")
        .arg(project)
        .arg("--target")
        .arg(platform.token())
        .args(["--profile", "dev"])
        .status()
        .unwrap_or_else(|error| panic!("run {}: {error}", cli.display()));
    cargo_lock.assert_unchanged();
    assert!(status.success(), "product build failed: {status}");
}

struct CargoLockSnapshot {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl CargoLockSnapshot {
    fn capture(workspace: &Path) -> Self {
        let path = workspace.join("Cargo.lock");
        let bytes =
            fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        Self { path, bytes }
    }

    fn assert_unchanged(&self) {
        let current = fs::read(&self.path)
            .unwrap_or_else(|error| panic!("read {}: {error}", self.path.display()));
        assert_eq!(current, self.bytes, "product build changed Cargo.lock");
    }
}
