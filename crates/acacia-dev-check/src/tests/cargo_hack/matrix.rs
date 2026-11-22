use super::*;
use acacia_dev_catalog::cargo_hack::matrix::{Check, Package, Target, package_checks};
use std::collections::BTreeMap;

fn matrix_fixture(
    name: &str,
    features: &[&str],
    source: &str,
) -> (tempfile::TempDir, BTreeMap<String, Vec<String>>) {
    let root = fixture(false);
    let mut manifest = format!(
        "[package]\nname = '{name}'\nversion = '0.1.0'\nedition = '2021'\npublish = false\n[features]\ndefault = ['std']\n"
    );
    let mut map = BTreeMap::from([("default".to_owned(), vec!["std".to_owned()])]);
    for feature in features {
        manifest.push_str(&format!("{feature} = []\n"));
        map.insert((*feature).to_owned(), Vec::new());
    }
    write(root.path(), "subject/Cargo.toml", &manifest);
    write(root.path(), "subject/src/lib.rs", source);
    let output = Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(root.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    (root, map)
}

fn run_check(root: &Path, check: &Check, print_only: bool) -> Output {
    let snapshot = snapshot(root);
    let mut command = Command::new("cargo");
    command.args(&check.args).arg("--offline");
    if print_only {
        command.arg("--print-command-list");
    }
    snapshot.configure_check(&mut command);
    let output = command.output().unwrap();
    snapshot.finish(output.status.success()).unwrap();
    output
}

fn native_target() -> Target {
    if cfg!(target_os = "macos") {
        Target::Macos
    } else if cfg!(target_os = "windows") {
        Target::Windows
    } else {
        Target::Linux
    }
}

const SCRIPT_FEATURES: &[&str] = &["std", "plugin", "assets", "dimension-2d", "dimension-3d"];

const RUNTIME_FEATURES: &[&str] = &[
    "std",
    "dimension-2d",
    "dimension-3d",
    "acacia-rendering2d",
    "acacia-rendering3d",
    "scripting-rs",
    "native-plugin-dylib",
    "native-plugin-embedded",
    "linux-x11",
    "linux-wayland",
    "editor-host",
];

#[test]
fn depth_two_really_checks_the_combined_dimensions() {
    let (root, features) = matrix_fixture(
        "acacia-script-rs",
        SCRIPT_FEATURES,
        "#![no_std]\n#[cfg(all(feature = \"dimension-2d\", feature = \"dimension-3d\"))]\ncompile_error!(\"dimension pair reached\");\n",
    );
    let package = Package {
        name: "acacia-script-rs",
        features: &features,
        library: true,
    };
    let checks = package_checks(&package).unwrap();
    let check = checks
        .iter()
        .find(|check| check.target == native_target() && check.mode == "pairs")
        .unwrap();
    let output = run_check(root.path(), check, false);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("dimension pair reached"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[cfg_attr(
    coverage,
    ignore = "the bare no_std target has no profiler runtime for coverage instrumentation"
)]
fn bare_matrix_compiles_without_default_or_std_but_includes_plugin_and_both_dimensions() {
    let (root, features) = matrix_fixture(
        "acacia-script-rs",
        SCRIPT_FEATURES,
        "#![no_std]\n#[cfg(feature = \"std\")]\ncompile_error!(\"std leaked into bare matrix\");\n",
    );
    let package = Package {
        name: "acacia-script-rs",
        features: &features,
        library: true,
    };
    for check in package_checks(&package)
        .unwrap()
        .iter()
        .filter(|check| check.target == Target::Bare)
    {
        let output = run_check(root.path(), check, false);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(log.contains("aarch64-unknown-none"));
        assert!(log.contains("plugin"));
        if check.mode == "pairs" {
            assert!(log.contains("dimension-2d,dimension-3d"), "{log}");
        }
    }
    for (name, declared) in [
        ("acacia-core", vec!["std"]),
        ("acacia-asset", vec!["std", "authoring"]),
        ("acacia-loader", vec!["std", "hot-reload"]),
        ("acacia-binary", vec!["std", "typed-payload-encoding"]),
    ] {
        let (root, features) = matrix_fixture(
            name,
            &declared,
            "#![no_std]\n#[cfg(feature = \"std\")]\ncompile_error!(\"default std must stay out of bare libraries\");\n",
        );
        let checks = package_checks(&Package {
            name,
            features: &features,
            library: true,
        })
        .unwrap();
        let bare = checks
            .iter()
            .filter(|check| check.target == Target::Bare)
            .collect::<Vec<_>>();
        assert_eq!(bare.len(), 1, "{name}");
        let output = run_check(root.path(), bare[0], false);
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{name}: {log}");
        assert!(log.contains("--no-default-features"), "{log}");
        if name == "acacia-binary" {
            assert!(log.contains("--features typed-payload-encoding"), "{log}");
        } else {
            assert_eq!(bare[0].mode, "baseline");
            assert!(!log.contains("--features"), "{log}");
        }
    }
}

#[test]
fn only_powersets_receive_the_real_runtime_product_exclusion() {
    let (root, features) = matrix_fixture(
        "acacia-runtime",
        RUNTIME_FEATURES,
        "#![no_std]\n#[cfg(all(feature = \"native-plugin-dylib\", feature = \"native-plugin-embedded\"))]\ncompile_error!(\"incompatible runtime products\");\n",
    );
    let package = Package {
        name: "acacia-runtime",
        features: &features,
        library: true,
    };
    for check in package_checks(&package).unwrap() {
        let powerset = check.mode == "pairs";
        assert_eq!(
            check
                .args
                .iter()
                .any(|arg| arg == "--mutually-exclusive-features"),
            powerset
        );
        assert!(check.args.iter().any(|arg| arg == "--exclude-all-features"));
        if check.target == native_target() {
            let output = run_check(root.path(), &check, false);
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
}

#[test]
fn linux_window_crates_keep_a_display_backend_in_every_linux_run() {
    for (name, backend, declared) in [
        (
            "acacia-winit",
            "x11",
            &["std", "x11", "wayland", "server"][..],
        ),
        ("acacia-runtime", "linux-x11", RUNTIME_FEATURES),
    ] {
        let (root, features) = matrix_fixture(name, declared, "#![no_std]\n");
        let package = Package {
            name,
            features: &features,
            library: true,
        };
        for check in package_checks(&package).unwrap() {
            let linux = check.target == Target::Linux;
            assert_eq!(
                check
                    .args
                    .windows(2)
                    .any(|pair| pair == ["--features", backend]),
                linux,
                "{name}"
            );
            if !linux {
                continue;
            }
            let output = run_check(root.path(), &check, true);
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let commands = String::from_utf8_lossy(&output.stdout);
            assert!(commands.contains("--no-default-features"), "{commands}");
            assert!(
                commands
                    .lines()
                    .all(|command| command.contains(&format!("--features {backend}"))),
                "{commands}"
            );
        }
    }
}

#[test]
fn target_selection_excludes_authoring_only_on_windows_and_keeps_default_free_baselines() {
    let (root, features) = matrix_fixture(
        "acacia-app",
        &[
            "std",
            "dimension-2d",
            "dimension-3d",
            "native-plugin-dylib",
            "native-plugin-embedded",
            "authoring",
        ],
        "#![no_std]\n",
    );
    let package = Package {
        name: "acacia-app",
        features: &features,
        library: true,
    };
    for check in package_checks(&package).unwrap() {
        let output = run_check(root.path(), &check, true);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let commands = String::from_utf8_lossy(&output.stdout);
        assert!(commands.contains("--no-default-features"), "{commands}");
        assert_eq!(
            commands.contains("--features authoring"),
            matches!(check.target, Target::Linux | Target::Macos),
            "{commands}"
        );
        if check.mode == "pairs" {
            assert!(commands.contains("dimension-2d,dimension-3d"), "{commands}");
        }
    }
    for name in [
        "acacia-build",
        "acacia-dev-check",
        "acacia-import",
        "acacia-cli",
        "acacia-editor",
    ] {
        let (root, features) = matrix_fixture(name, &["std"], "pub fn tool() {}\n");
        let checks = package_checks(&Package {
            name,
            features: &features,
            library: true,
        })
        .unwrap();
        assert!(
            checks
                .iter()
                .all(|check| matches!(check.target, Target::Linux | Target::Macos))
        );
        for target in [Target::Linux, Target::Macos] {
            let each = checks
                .iter()
                .find(|check| check.target == target && check.mode == "each")
                .unwrap();
            let output = run_check(root.path(), each, true);
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
    let features = BTreeMap::from([
        ("default".to_owned(), vec!["capture".to_owned()]),
        ("capture".to_owned(), vec![]),
    ]);
    let checks = package_checks(&Package {
        name: "acacia-engine-identity",
        features: &features,
        library: true,
    })
    .unwrap();
    let windows = checks
        .iter()
        .find(|check| check.target == Target::Windows)
        .unwrap();
    assert!(
        windows
            .args
            .windows(2)
            .any(|pair| pair == ["--exclude-features", "capture,default"])
    );
}

#[test]
fn stale_selected_feature_names_fail_instead_of_shrinking_the_matrix() {
    let (root, features) = matrix_fixture(
        "acacia-script-rs",
        &["std", "plugin", "dimension-2d", "dimension-3d"],
        "#![no_std]\n",
    );
    let package = Package {
        name: "acacia-script-rs",
        features: &features,
        library: true,
    };
    let checks = package_checks(&package).unwrap();
    let check = checks
        .iter()
        .find(|check| check.target == native_target() && check.mode == "pairs")
        .unwrap();
    let output = run_check(root.path(), check, false);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("assets"));
    let unknown = Package {
        name: "new-host-tool",
        features: &features,
        library: true,
    };
    assert!(
        package_checks(&unknown)
            .err()
            .unwrap()
            .contains("no platform classification")
    );
}

#[test]
#[cfg(target_os = "linux")]
fn warning_rows_deny_workspace_warnings_but_allow_vendored_path_dependencies() {
    let (root, features) = matrix_fixture(
        "acacia-import",
        &["std"],
        "pub fn check() { third_party::value(); }\n",
    );
    write(
        root.path(),
        "Cargo.toml",
        "[workspace]\nmembers = ['subject', 'dependency']\nexclude = ['third-party']\nresolver = '2'\n",
    );
    let manifest = root.path().join("subject/Cargo.toml");
    let mut contents = fs::read_to_string(&manifest).unwrap();
    contents.push_str("[dependencies]\nthird-party = { path = '../third-party' }\n");
    fs::write(manifest, contents).unwrap();
    write(
        root.path(),
        "third-party/Cargo.toml",
        "[package]\nname = 'third-party'\nversion = '0.1.0'\n[workspace]\n",
    );
    write(
        root.path(),
        "third-party/src/lib.rs",
        "pub fn value() {}\nfn unused() {}\n",
    );
    let wrapper = ".config/cargo/deny-warnings";
    let destination = root.path().join(wrapper);
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    fs::copy(
        acacia_dev_support::workspace_root().unwrap().join(wrapper),
        destination,
    )
    .unwrap();
    git_add(root.path(), ".");
    let lock = root.path().join("Cargo.lock");
    let contents = fs::read_to_string(&lock).unwrap().replace(
        "name = \"acacia-import\"\nversion = \"0.1.0\"",
        "name = \"acacia-import\"\nversion = \"0.1.0\"\ndependencies = [\"third-party\"]",
    );
    fs::write(
        lock,
        format!("{contents}\n[[package]]\nname = \"third-party\"\nversion = \"0.1.0\"\n"),
    )
    .unwrap();
    let checks = package_checks(&Package {
        name: "acacia-import",
        features: &features,
        library: true,
    })
    .unwrap();
    let check = checks
        .iter()
        .find(|check| check.target == Target::Linux && check.mode == "each")
        .unwrap();
    let output = run_check(root.path(), check, false);
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("function `unused` is never used"), "{log}");
    write(
        root.path(),
        "subject/src/lib.rs",
        "pub fn check() { third_party::value(); }\nfn workspace_unused() {}\n",
    );
    let output = run_check(root.path(), check, false);
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{log}");
    assert!(
        log.contains("function `workspace_unused` is never used"),
        "{log}"
    );
}
