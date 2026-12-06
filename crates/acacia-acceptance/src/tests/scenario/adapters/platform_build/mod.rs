use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;
use crate::{
    CapabilityPreflightOutcome,
    contract::{AndroidToolchainOwner, TargetDeviceOwner, WebToolchainOwner},
    contract::{RunnerCapability, runner_capability},
};

mod cargo_environment;
mod retained_paths;
mod target_device;

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);

struct TestRoot {
    root: PathBuf,
    project: PathBuf,
}

impl TestRoot {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "acacia-platform-build-adapter-{}-{label}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let project = root.join("project");
        fs::create_dir(&project).unwrap();
        Self { root, project }
    }

    fn path(&self) -> &Path {
        &self.project
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

fn executable(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"reviewed platform tool executable").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let mut permissions = path.metadata().unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).unwrap();
    }
}

/// The C compiler a Web decision's lease retains.
fn web_clang(root: &Path) -> PathBuf {
    root.join("clang/bin")
        .join(if cfg!(windows) { "clang.exe" } else { "clang" })
}

fn decision(target: PlatformTarget, root: &Path) -> (CapabilityExecutionDecision, PathBuf) {
    let execution_id =
        crate::ScenarioExecutionId::ordinary(crate::GherkinScenarioId::parse("platform-adapter-test-001").unwrap());
    let (capability, lease, cargo_directory) = match target {
        PlatformTarget::AndroidArm64 => {
            let sdk = root.join("sdk");
            let ndk = root.join("sdk/ndk/26.1");
            let ndk_bin = ndk.join("toolchains/llvm/prebuilt/host/bin");
            let rustc = root.join("rust/bin/rustc");
            let cargo = root.join("rust/bin/cargo");
            for path in [
                rustc.clone(),
                cargo.clone(),
                ndk_bin.join("aarch64-linux-android26-clang.cmd"),
                ndk_bin.join("aarch64-linux-android26-clang++.cmd"),
                ndk_bin.join("clang"),
                ndk_bin.join("clang++"),
                ndk_bin.join("ld.lld"),
                ndk_bin.join("llvm-ar.exe"),
            ] {
                executable(&path);
            }
            fs::create_dir_all(root.join("rust/lib/rustlib/aarch64-linux-android/lib")).unwrap();
            let owner = AndroidToolchainOwner::new(
                sdk.clone(),
                ndk.clone(),
                ndk_bin,
                rustc.clone(),
                cargo.clone(),
                root.join("rust/lib/rustlib/aarch64-linux-android/lib"),
            )
            .unwrap();
            let lease = CapabilityProbeLease::from_android_toolchain_probe(
                "android-build-toolchain",
                crate::CapabilityProbeFacts::AndroidToolchain {
                    sdk_root: sdk,
                    ndk_root: ndk,
                    rustc_path: rustc,
                    target: "aarch64-linux-android".to_owned(),
                },
                owner,
            )
            .unwrap();
            (
                ScenarioCapability::AndroidToolchain,
                lease,
                cargo.parent().unwrap().to_path_buf(),
            )
        }
        PlatformTarget::WebWasm32 => {
            let rustc = root.join("rust/bin/rustc");
            let cargo = root.join("rust/bin/cargo");
            let rust_lld = root.join("rust/lib/rustlib/host-triple/bin").join(if cfg!(windows) {
                "rust-lld.exe"
            } else {
                "rust-lld"
            });
            let clang = web_clang(root);
            executable(&rustc);
            executable(&cargo);
            executable(&rust_lld);
            executable(&clang);
            fs::create_dir_all(root.join("rust/lib/rustlib/wasm32-unknown-unknown/lib")).unwrap();
            let owner = WebToolchainOwner::new(
                rustc.clone(),
                cargo.clone(),
                clang,
                root.join("rust/lib/rustlib/wasm32-unknown-unknown/lib"),
            )
            .unwrap();
            let lease = CapabilityProbeLease::from_web_toolchain_probe(
                "web-rust-toolchain",
                crate::CapabilityProbeFacts::WebToolchain {
                    rustc_path: rustc,
                    target: "wasm32-unknown-unknown".to_owned(),
                },
                owner,
            )
            .unwrap();
            (
                ScenarioCapability::WebToolchain,
                lease,
                cargo.parent().unwrap().to_path_buf(),
            )
        }
        PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android => {
            panic!("test only constructs reviewed build targets")
        }
    };
    let requirement = RunnerCapability {
        capability,
        environment_variable: "ACACIA_TEST_PLATFORM_TOOLCHAIN",
        required_value: "1",
    };
    let containment = CapabilityProbeLease::complete_descendant_containment_for_test("containment", || {
        Some(crate::ProcessContainmentGuarantee::CompleteDescendantTree)
    });
    (
        CapabilityExecutionDecision::for_test(
            execution_id,
            vec![
                CapabilityPreflightOutcome::Available {
                    requirement,
                    probe: lease,
                },
                CapabilityPreflightOutcome::Available {
                    requirement: runner_capability(ScenarioCapability::CompleteDescendantContainment),
                    probe: containment,
                },
            ],
        ),
        cargo_directory,
    )
}

fn command_environment(command: &Command) -> BTreeMap<OsString, Option<OsString>> {
    command
        .get_envs()
        .map(|(name, value)| (name.to_os_string(), value.map(|value| value.to_os_string())))
        .collect()
}

fn expected_system_command_directories() -> Vec<PathBuf> {
    let mut retained = std::collections::BTreeSet::new();
    super::environment::system_command_directories()
        .unwrap()
        .into_iter()
        .filter(|path| retained.insert(path.clone()))
        .collect()
}

#[test]
fn web_adapter_applies_retained_rustc_and_cargo_path_to_child_only() {
    let fixture = TestRoot::new("web");
    let root = fixture.path();
    let (decision, cargo_directory) = decision(PlatformTarget::WebWasm32, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    let mut command = Command::new("worker");
    command
        .env("PATH", root.join("inherited"))
        .env("RUSTC_WRAPPER", root.join("wrapper"))
        .env("RUSTFLAGS", "-C target-cpu=native")
        .env("GIT_CONFIG_GLOBAL", root.join("git-config"))
        .env("LD_PRELOAD", root.join("injected"))
        .env("HOST_CC", root.join("host-cc"))
        .env("PKG_CONFIG_PATH", root.join("pkgconfig"))
        .env("WINDIR", root.join("hostile-windows"))
        .env("SystemRoot", root.join("hostile-windows"));
    adapter.configure_child(&mut command).unwrap();
    let environment = command_environment(&command);
    assert_eq!(command.get_current_dir(), Some(root));
    assert_eq!(
        environment.get(OsStr::new("RUSTC")).and_then(|value| value.as_deref()),
        Some(root.join("rust/bin/rustc").as_os_str())
    );
    // cc-rs gets the retained clang by path; the controlled PATH stays narrow.
    assert_eq!(
        environment
            .get(OsStr::new(PLATFORM_WEB_C_COMPILER_ENV))
            .and_then(|value| value.as_deref()),
        Some(web_clang(root).as_os_str())
    );
    let path = environment.get(OsStr::new("PATH")).and_then(Option::as_ref).unwrap();
    assert_eq!(
        std::env::split_paths(path).collect::<Vec<_>>(),
        [vec![cargo_directory], expected_system_command_directories()].concat()
    );
    assert_eq!(
        environment
            .get(OsStr::new("RUSTC_WRAPPER"))
            .and_then(|value| value.as_deref()),
        Some(OsStr::new(""))
    );
    assert_eq!(
        environment
            .get(OsStr::new("RUSTFLAGS"))
            .and_then(|value| value.as_deref()),
        Some(OsStr::new(""))
    );
    for variable in ["GIT_CONFIG_GLOBAL", "LD_PRELOAD", "HOST_CC", "PKG_CONFIG_PATH"] {
        assert!(!environment.contains_key(OsStr::new(variable)));
    }
    #[cfg(unix)]
    for variable in ["WINDIR", "SystemRoot"] {
        assert!(!environment.contains_key(OsStr::new(variable)));
    }
    #[cfg(windows)]
    {
        let windows_root = expected_system_command_directories().into_iter().last().unwrap();
        for variable in ["WINDIR", "SystemRoot"] {
            assert_eq!(
                environment.get(OsStr::new(variable)).and_then(|value| value.as_deref()),
                Some(windows_root.as_os_str())
            );
        }
        assert_ne!(windows_root, root.join("hostile-windows"));
    }
    assert_eq!(adapter.probe_id().unwrap(), "web-rust-toolchain");
    assert!(!environment.contains_key(OsStr::new(PLATFORM_EXECUTABLE_IDENTITY_ENV)));
}

#[test]
fn android_adapter_applies_exact_sdk_ndk_and_rust_paths_without_java() {
    let fixture = TestRoot::new("android");
    let root = fixture.path();
    let (decision, cargo_directory) = decision(PlatformTarget::AndroidArm64, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::AndroidArm64,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    let mut command = Command::new("worker");
    command
        .env("PATH", root.join("inherited"))
        .env("JAVA_HOME", root.join("ambient-jdk"))
        .env("GRADLE_OPTS", "ambient");
    adapter.configure_child(&mut command).unwrap();
    let environment = command_environment(&command);
    for (name, path) in [
        ("ANDROID_HOME", root.join("sdk")),
        ("ANDROID_SDK_ROOT", root.join("sdk")),
        ("ANDROID_NDK_HOME", root.join("sdk/ndk/26.1")),
        ("RUSTC", root.join("rust/bin/rustc")),
    ] {
        assert_eq!(
            environment.get(OsStr::new(name)).and_then(|value| value.as_deref()),
            Some(path.as_os_str())
        );
    }
    let path = environment.get(OsStr::new("PATH")).and_then(Option::as_ref).unwrap();
    assert_eq!(
        std::env::split_paths(path).collect::<Vec<_>>(),
        [
            vec![
                root.join("sdk/ndk/26.1/toolchains/llvm/prebuilt/host/bin"),
                cargo_directory,
            ],
            expected_system_command_directories(),
        ]
        .concat()
    );
    assert!(!environment.contains_key(OsStr::new("JAVA_HOME")));
    assert!(!environment.contains_key(OsStr::new("GRADLE_OPTS")));
}

#[test]
fn adapter_rejects_a_lease_for_the_other_platform_target() {
    let fixture = TestRoot::new("mismatch");
    let root = fixture.path();
    let (web, _) = decision(PlatformTarget::WebWasm32, root);
    let error = PlatformBuildAdapter::install(
        PlatformTarget::AndroidArm64,
        ClockControl::None,
        &web,
        root,
        &mut ScenarioAdapterResources::default(),
    )
    .unwrap_err();
    assert!(error.contains("unexpected `web-toolchain`"), "{error}");
}

#[test]
fn adapter_rejects_missing_or_duplicate_functional_and_containment_leases() {
    let fixture = TestRoot::new("lease-inventory");
    let root = fixture.path();
    let (complete, _) = decision(PlatformTarget::WebWasm32, root);

    for (missing, expected) in [
        (
            ScenarioCapability::CompleteDescendantContainment,
            "requires exactly one separate `complete-descendant-containment` lease",
        ),
        (
            ScenarioCapability::WebToolchain,
            "has no retained `web-toolchain` functional lease",
        ),
    ] {
        let outcomes = complete
            .outcomes()
            .iter()
            .filter(|outcome| match outcome {
                CapabilityPreflightOutcome::Available { requirement, .. }
                | CapabilityPreflightOutcome::Unavailable { requirement, .. }
                | CapabilityPreflightOutcome::Failed { requirement, .. } => requirement.capability != missing,
            })
            .cloned()
            .collect();
        let incomplete = CapabilityExecutionDecision::for_test(complete.execution_id().clone(), outcomes);
        let error = PlatformBuildAdapter::install(
            PlatformTarget::WebWasm32,
            ClockControl::None,
            &incomplete,
            root,
            &mut ScenarioAdapterResources::default(),
        )
        .unwrap_err();
        assert!(error.contains(expected), "{error}");
    }

    let mut duplicate_outcomes = complete.outcomes().to_vec();
    let duplicate = duplicate_outcomes
        .iter()
        .find(|outcome| {
            matches!(
                outcome,
                CapabilityPreflightOutcome::Available { requirement, .. }
                    if requirement.capability == ScenarioCapability::WebToolchain
            )
        })
        .unwrap()
        .clone();
    duplicate_outcomes.push(duplicate);
    let duplicate = CapabilityExecutionDecision::for_test(complete.execution_id().clone(), duplicate_outcomes);
    let error = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        ClockControl::None,
        &duplicate,
        root,
        &mut ScenarioAdapterResources::default(),
    )
    .unwrap_err();
    assert!(error.contains("duplicate `web-toolchain` leases"), "{error}");
}

#[test]
fn close_drops_the_adapter_lease_and_blocks_later_child_configuration() {
    let fixture = TestRoot::new("close");
    let root = fixture.path();
    let (decision, _) = decision(PlatformTarget::WebWasm32, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    assert!(resources.close_all().failures.is_empty());
    let error = adapter.configure_child(&mut Command::new("worker")).unwrap_err();
    assert!(error.contains("closed"));
}

#[test]
fn child_configuration_rejects_an_executable_changed_after_probe() {
    let fixture = TestRoot::new("changed");
    let root = fixture.path();
    let (decision, _) = decision(PlatformTarget::WebWasm32, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    fs::write(root.join("rust/bin/rustc"), b"changed executable").unwrap();
    let error = adapter.configure_child(&mut Command::new("worker")).unwrap_err();
    assert!(error.contains("identity changed after probe"));
}

#[test]
fn web_child_rejects_a_changed_external_linker_after_probe() {
    let fixture = TestRoot::new("changed-web-linker");
    let root = fixture.path();
    let (decision, _) = decision(PlatformTarget::WebWasm32, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    let linker =
        root.join("rust/lib/rustlib/host-triple/bin")
            .join(if cfg!(windows) { "rust-lld.exe" } else { "rust-lld" });
    fs::write(linker, b"changed Web Rust linker").unwrap();

    let error = adapter.configure_child(&mut Command::new("worker")).unwrap_err();
    assert!(error.contains("Web Rust linker identity changed"));
}

#[test]
fn web_child_rejects_a_changed_c_compiler_after_probe() {
    let fixture = TestRoot::new("changed-web-c-compiler");
    let root = fixture.path();
    let (decision, _) = decision(PlatformTarget::WebWasm32, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::WebWasm32,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    fs::write(web_clang(root), b"changed Web C compiler").unwrap();

    let error = adapter.configure_child(&mut Command::new("worker")).unwrap_err();
    assert!(
        error.starts_with("Web C compiler identity changed after probe"),
        "{error}"
    );
}

#[test]
fn android_child_rejects_a_changed_driver_behind_unchanged_target_wrappers() {
    let fixture = TestRoot::new("changed-android-driver");
    let root = fixture.path();
    let (decision, _) = decision(PlatformTarget::AndroidArm64, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::AndroidArm64,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    let ndk_bin = root.join("sdk/ndk/26.1/toolchains/llvm/prebuilt/host/bin");
    let clang_wrapper = fs::read(ndk_bin.join("aarch64-linux-android26-clang.cmd")).unwrap();
    fs::write(ndk_bin.join("clang"), b"changed canonical compiler driver").unwrap();

    let error = adapter.configure_child(&mut Command::new("worker")).unwrap_err();
    assert!(error.contains("Android C compiler driver identity changed"));
    assert_eq!(
        fs::read(ndk_bin.join("aarch64-linux-android26-clang.cmd")).unwrap(),
        clang_wrapper
    );
}

#[test]
fn android_child_rejects_a_changed_linker_behind_unchanged_target_wrappers() {
    let fixture = TestRoot::new("changed-android-linker");
    let root = fixture.path();
    let (decision, _) = decision(PlatformTarget::AndroidArm64, root);
    let mut resources = ScenarioAdapterResources::default();
    let adapter = PlatformBuildAdapter::install(
        PlatformTarget::AndroidArm64,
        ClockControl::None,
        &decision,
        root,
        &mut resources,
    )
    .unwrap();
    let ndk_bin = root.join("sdk/ndk/26.1/toolchains/llvm/prebuilt/host/bin");
    let clang_wrapper = fs::read(ndk_bin.join("aarch64-linux-android26-clang.cmd")).unwrap();
    fs::write(ndk_bin.join("ld.lld"), b"changed canonical linker").unwrap();

    let error = adapter.configure_child(&mut Command::new("worker")).unwrap_err();
    assert!(error.contains("Android linker identity changed"));
    assert_eq!(
        fs::read(ndk_bin.join("aarch64-linux-android26-clang.cmd")).unwrap(),
        clang_wrapper
    );
}
