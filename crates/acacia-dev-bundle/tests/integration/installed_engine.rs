//! An installed engine builds a C# sample and a native-plugin sample, for the
//! client and the dedicated server, with no engine checkout in reach, no .NET
//! SDK but its own and no development packages, and writes only where the
//! user's own directories are.
//!
//! The test exports the checkout it was built from (its tracked files,
//! `vendor/` and the engine stamp, without `.git`), installs a CLI-only dev
//! bundle built from that export into a read-only prefix, and deletes the
//! export with everything its build wrote. The installed CLI then runs with a
//! cleared environment in which the user's directories are the sandbox's
//! ACACIA_HOME, CARGO_HOME, rustup home, temporary directory and projects, and
//! the home itself stays empty.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use acacia_engine_identity::{ENGINE_IDENTITY_FILE, capture};
use acacia_paths::{
    AcaciaPaths,
    install::{Bundle, Tool},
};
use acacia_project::{
    native_plugins::engine_snapshot,
    scaffold::{PackageScaffoldOptions, create_project_with_packages},
};

/// The engine packages the two samples enable, and so the bundle's. Audio and
/// input link the operating system's sound and device libraries, and 3D
/// animation compiles the C++ sources the bundle ships.
const SAMPLE_PACKAGES: &str = "acacia-animation3d,acacia-audio,acacia-input,acacia-script-cs,acacia-script-rs";
const SLOT: &str = "isolation";

#[test]
#[ignore = "exports the engine, installs a CLI bundle built from it and builds two samples with it; \
            run by release.installed-engine-isolation"]
fn an_installed_engine_builds_samples_without_a_checkout_or_stray_writes() {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the crate lives in <checkout>/crates/acacia-dev-bundle")
        .canonicalize()
        .unwrap();
    let temp = tempfile::Builder::new().prefix("installed-engine-").tempdir().unwrap();
    let sandbox = temp.path().canonicalize().unwrap();
    assert!(
        !sandbox.starts_with(&checkout),
        "the sandbox {} must lie outside the checkout, whose cargo configuration it would inherit",
        sandbox.display()
    );
    let _restore = RestoreWrite(sandbox.clone());

    let payload = install_from_export(&checkout, &sandbox);
    let cli = Bundle::prefix(payload.clone()).tool(Tool::Cli);
    make_read_only(&sandbox.join("prefix"));
    let payload_files = engine_snapshot::inventory(&payload).unwrap();

    let user = User::create(&sandbox.join("user"));
    let csharp = user.projects.join("csharp");
    create_project_with_packages(
        &csharp,
        "csharp",
        PackageScaffoldOptions {
            engine_packages: ["acacia-animation3d", "acacia-audio", "acacia-input", "acacia-script-cs"]
                .map(str::to_string)
                .to_vec(),
            skip_git_init: true,
            ..Default::default()
        },
    )
    .unwrap();
    let native = user.projects.join("native");
    run(
        user.command(&cli)
            .arg("new")
            .arg(&native)
            .args(["--template", "sample-rust-minimal", "--no-git"]),
        "acacia new --template sample-rust-minimal",
    );
    for project in [&csharp, &native] {
        for role in ["client", "server"] {
            run(
                user.command(&cli)
                    .args(["build", "--role", role, "--project"])
                    .arg(project),
                &format!("acacia build --role {role} --project {}", project.display()),
            );
        }
    }

    assert!(
        engine_snapshot::inventory(&payload).unwrap() == payload_files,
        "building the samples changed the installed payload {}",
        payload.display()
    );
    assert_eq!(entries(&sandbox), names(["prefix", "user"]), "the sandbox");
    assert_eq!(
        entries(&user.root),
        names(["acacia", "cargo", "home", "projects", "rustup", "tmp"]),
        "the user's directories"
    );
    let toolchains = AcaciaPaths::from_root(user.root.join("acacia"))
        .cache_dir()
        .join("toolchains/dotnet");
    for identity in entries(&toolchains) {
        assert_eq!(
            entries(&toolchains.join(&identity)),
            names(["cli-home"]),
            "the builds use the SDK of the install, so the cache holds only the home of its commands"
        );
    }
    let stray: Vec<String> = entries(&user.home)
        .iter()
        .flat_map(|name| files_under(&user.home.join(name)))
        .map(|file| file.strip_prefix(&user.home).unwrap().display().to_string())
        .collect();
    assert_eq!(
        entries(&user.home),
        names([]),
        "the builds wrote into the user's home:\n{}",
        stray.join("\n")
    );
}

/// Exports the engine at `checkout` into the sandbox, installs a CLI-only
/// dev bundle of the samples' packages built from the export into
/// `<sandbox>/prefix`, then deletes the export and the home its build wrote
/// to. Answers the installed payload.
fn install_from_export(checkout: &Path, sandbox: &Path) -> PathBuf {
    let export = sandbox.join("export");
    let retained = engine_snapshot::retain(checkout, &export).unwrap();
    capture::write(&export.join(ENGINE_IDENTITY_FILE), &retained.identity).unwrap();
    let stage_home = sandbox.join("stage-home");
    seed_dotnet_sdk(&stage_home);

    let stdout = run(
        Command::new(env!("CARGO_BIN_EXE_acacia-dev-bundle"))
            .args(["dev", "install", SLOT, SAMPLE_PACKAGES, "--prefix"])
            .arg(sandbox.join("prefix"))
            .current_dir(&export)
            .env("ACACIA_HOME", &stage_home)
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("CARGO_BUILD_BUILD_DIR"),
        "dev install from the export",
    );
    let installed = format!("installed bundle '{SLOT}' at ");
    let payload = stdout
        .lines()
        .find_map(|line| line.strip_prefix(&installed))
        .unwrap_or_else(|| panic!("dev install named no payload:\n{stdout}"));

    fs::remove_dir_all(&export).unwrap();
    fs::remove_dir_all(&stage_home).unwrap();
    PathBuf::from(payload)
}

/// Copies the host's provisioned .NET SDK into the cache of `acacia_home`,
/// where the engine looks for it, so no build downloads one.
fn seed_dotnet_sdk(acacia_home: &Path) {
    let sdk = acacia_scripting_build::find_pinned_dotnet_sdk()
        .unwrap()
        .expect("the host has the pinned .NET SDK the step's dotnet need provisions");
    let host_cache = AcaciaPaths::discover().unwrap().cache_dir().to_path_buf();
    let destination = AcaciaPaths::from_root(acacia_home)
        .cache_dir()
        .join(sdk.strip_prefix(&host_cache).unwrap());
    acacia_fs::copy_dir_recursive(&sdk, &destination).unwrap();
}

/// The directories a user of the installed engine owns, all in the sandbox.
struct User {
    root: PathBuf,
    home: PathBuf,
    projects: PathBuf,
}

impl User {
    fn create(root: &Path) -> Self {
        for directory in ["acacia", "cargo", "home", "projects", "rustup", "tmp"] {
            fs::create_dir_all(root.join(directory)).unwrap();
        }
        Self {
            root: root.to_path_buf(),
            home: root.join("home"),
            projects: root.join("projects"),
        }
    }

    /// `program` with only the user's environment. `PATH` holds the Rust
    /// toolchain this test was built with, never a rustup proxy, and the
    /// system's tools. The sandbox may lie below a directory whose cargo
    /// configuration names a compiler wrapper; an empty `RUSTC_WRAPPER`
    /// keeps every compile in that toolchain. `PKG_CONFIG` and `CMAKE` name no
    /// program, so a build that needs a development package or CMake fails
    /// here as it does for a user who has none.
    fn command(&self, program: &Path) -> Command {
        let cargo = PathBuf::from(env::var_os("CARGO").expect("cargo names itself in CARGO for the tests it runs"));
        let toolchain = cargo.parent().expect("cargo lives in its toolchain's bin directory");
        let path = env::join_paths([
            toolchain,
            Path::new("/usr/local/bin"),
            Path::new("/usr/bin"),
            Path::new("/bin"),
        ])
        .unwrap();
        let mut command = Command::new(program);
        command
            .env_clear()
            .current_dir(&self.projects)
            .env("PATH", path)
            .env("HOME", &self.home)
            .env("ACACIA_HOME", self.root.join("acacia"))
            .env("CARGO_HOME", self.root.join("cargo"))
            .env("RUSTUP_HOME", self.root.join("rustup"))
            .env("TMPDIR", self.root.join("tmp"))
            .env("RUSTC_WRAPPER", "")
            .env("PKG_CONFIG", self.root.join("no-pkg-config"))
            .env("CMAKE", self.root.join("no-cmake"));
        command
    }
}

/// Runs `command`, which must succeed, with its standard error on the test's
/// and answers its standard output.
fn run(command: &mut Command, what: &str) -> String {
    let output = command
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .output()
        .unwrap_or_else(|error| panic!("{what}: {error}"));
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(output.status.success(), "{what} failed ({}):\n{stdout}", output.status);
    stdout
}

fn entries(directory: &Path) -> BTreeSet<String> {
    fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

fn names<const N: usize>(names: [&str; N]) -> BTreeSet<String> {
    names.into_iter().map(str::to_string).collect()
}

/// `path` itself when it is no directory, else every file below it.
fn files_under(path: &Path) -> Vec<PathBuf> {
    if fs::symlink_metadata(path).unwrap().is_dir() {
        acacia_fs::walk_files(path, acacia_fs::WalkOptions::default()).unwrap()
    } else {
        vec![path.to_path_buf()]
    }
}

/// Takes write permission from everything under `root`, as a system-wide
/// install would.
fn make_read_only(root: &Path) {
    let mut modes = BTreeMap::new();
    collect_modes(root, &mut modes);
    for (path, mode) in modes.into_iter().rev() {
        fs::set_permissions(&path, fs::Permissions::from_mode(mode & !0o222)).unwrap();
    }
}

fn collect_modes(path: &Path, modes: &mut BTreeMap<PathBuf, u32>) {
    let metadata = fs::symlink_metadata(path).unwrap();
    if metadata.file_type().is_symlink() {
        return;
    }
    modes.insert(path.to_path_buf(), metadata.permissions().mode());
    if metadata.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            collect_modes(&entry.unwrap().path(), modes);
        }
    }
}

/// Gives every directory under the sandbox its owner's write permission
/// back when the test ends, so the sandbox can be removed.
struct RestoreWrite(PathBuf);

impl Drop for RestoreWrite {
    fn drop(&mut self) {
        restore_write(&self.0);
    }
}

fn restore_write(path: &Path) {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return;
    };
    if !metadata.is_dir() {
        return;
    }
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(metadata.permissions().mode() | 0o200));
    for entry in fs::read_dir(path).into_iter().flatten().flatten() {
        restore_write(&entry.path());
    }
}
