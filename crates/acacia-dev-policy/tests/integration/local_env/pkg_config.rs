//! `.config/cargo/pkg-config`, the pkg-config x86_64 Linux build scripts run:
//! a library's devel files the host lacks come from local/sysroot.

use super::*;

/// A local/ folder whose sysroot holds `probe` 2.0, and a host pkgconfig
/// folder that holds `probe` 1.0 and `host-only` 1.0.
struct Machine {
    dir: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let module = |folder: &Path, name: &str, version: &str| {
            fs::create_dir_all(folder).unwrap();
            fs::write(
                folder.join(format!("{name}.pc")),
                format!("Name: {name}\nDescription: {name}\nVersion: {version}\n"),
            )
            .unwrap();
        };
        let sysroot = dir.path().join("local/sysroot/usr");
        module(&sysroot.join("lib64/pkgconfig"), "probe", "2.0");
        module(&sysroot.join("share/pkgconfig"), "shared", "2.0");
        module(&dir.path().join("host"), "probe", "1.0");
        module(&dir.path().join("host"), "host-only", "1.0");
        Self { dir }
    }

    /// The wrapper's `--modversion` of `name`, or `None` when it fails.
    fn version(&self, name: &str, configure: impl FnOnce(&mut Command)) -> Option<String> {
        let mut command = Command::new(root().join(".config/cargo/pkg-config"));
        command
            .args(["--modversion", name])
            .env("ACACIA_LOCAL_ROOT", self.dir.path().join("local"))
            .env("PKG_CONFIG_LIBDIR", self.dir.path().join("host"))
            .env_remove("PKG_CONFIG_PATH")
            .env_remove("ACACIA_CHECK_UNIT")
            .stdin(Stdio::null());
        configure(&mut command);
        let output = command.output().unwrap();
        output
            .status
            .success()
            .then(|| String::from_utf8(output.stdout).unwrap().trim().to_owned())
    }
}

#[test]
fn the_sysroot_fills_in_only_what_the_host_lacks() {
    let machine = Machine::new();
    assert_eq!(machine.version("host-only", |_| {}).as_deref(), Some("1.0"));
    assert_eq!(machine.version("probe", |_| {}).as_deref(), Some("1.0"));
    assert_eq!(machine.version("shared", |_| {}).as_deref(), Some("2.0"));
}

#[test]
fn ci_workers_and_machines_without_a_sysroot_keep_the_host_alone() {
    let machine = Machine::new();
    let unit = |command: &mut Command| {
        command.env("ACACIA_CHECK_UNIT", "1");
    };
    assert_eq!(machine.version("shared", unit), None);
    assert_eq!(machine.version("host-only", unit).as_deref(), Some("1.0"));

    fs::remove_dir_all(machine.dir.path().join("local/sysroot")).unwrap();
    assert_eq!(machine.version("shared", |_| {}), None);
    assert_eq!(machine.version("host-only", |_| {}).as_deref(), Some("1.0"));
}

#[test]
fn wrapper_skips_its_own_directory_on_path_and_fails_without_a_host_tool() {
    let machine = Machine::new();
    let wrapper_dir = root().join(".config/cargo");
    let host_path = std::env::var_os("PATH").unwrap_or_default();
    let mut shadowed_entries = vec![wrapper_dir.clone()];
    shadowed_entries.extend(std::env::split_paths(&host_path));
    let shadowed_path = std::env::join_paths(shadowed_entries).unwrap();

    assert_eq!(
        machine
            .version("shared", |command| {
                command.env("PATH", &shadowed_path);
            })
            .as_deref(),
        Some("2.0")
    );

    let output = Command::new(wrapper_dir.join("pkg-config"))
        .args(["--modversion", "shared"])
        .env("PATH", &wrapper_dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no host pkg-config or pkgconf"), "{stderr}");
}
