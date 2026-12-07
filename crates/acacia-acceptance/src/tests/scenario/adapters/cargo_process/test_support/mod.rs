use std::{
    ffi::{OsStr, OsString},
    fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

use super::*;
use crate::{GherkinScenarioId, ScenarioExecutionId};

static NEXT_ROOT: AtomicU64 = AtomicU64::new(0);
pub(super) const SCENARIO_CARGO_HOME_NAME: &str = ".acacia-acceptance-cargo-home";

pub(super) struct TestRoot {
    pub(super) root: PathBuf,
    pub(super) cargo_home: PathBuf,
    pub(super) cargo_target_root: PathBuf,
    pub(super) cargo: PathBuf,
    pub(super) cmake: PathBuf,
    /// The host PATH that the adapter retains `nasm` and `cmake` from.
    pub(super) host_path: OsString,
    pub(super) nasm: PathBuf,
    pub(super) pkg_config: PathBuf,
    pub(super) rustc: PathBuf,
    pub(super) scenario_root: PathBuf,
    pub(super) workspace_root: PathBuf,
}

impl TestRoot {
    pub(super) fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "acacia-cargo-process-adapter-{}-{}",
            std::process::id(),
            NEXT_ROOT.fetch_add(1, Ordering::Relaxed)
        ));
        let tools = root.join("tools");
        let pkg_tools = root.join("pkg-tools");
        let asm_tools = root.join("asm-tools");
        let build_tools = root.join("build-tools");
        let cargo_home = root.join("cargo-home");
        let cargo_target_root = root.join("cargo-target");
        let scenario_root = root.join("scenario");
        let workspace_root = scenario_root.join("project");
        fs::create_dir_all(&tools).unwrap();
        fs::create_dir_all(&pkg_tools).unwrap();
        fs::create_dir_all(&asm_tools).unwrap();
        fs::create_dir_all(&build_tools).unwrap();
        fs::create_dir_all(cargo_home.join("registry/cache")).unwrap();
        fs::create_dir_all(cargo_home.join("git/db")).unwrap();
        fs::write(cargo_home.join("registry/cache/sentinel"), b"cached-crate").unwrap();
        fs::write(cargo_home.join("git/db/sentinel"), b"cached-repo").unwrap();
        fs::create_dir_all(&cargo_target_root).unwrap();
        fs::create_dir_all(&workspace_root).unwrap();
        fs::write(
            workspace_root.join("Cargo.toml"),
            b"[package]\nname = \"reviewed-probe\"\nversion = \"0.0.0\"\n",
        )
        .unwrap();
        let cargo = tools.join(format!("cargo{}", std::env::consts::EXE_SUFFIX));
        let cmake = build_tools.join(format!("cmake{}", std::env::consts::EXE_SUFFIX));
        let nasm = asm_tools.join(format!("nasm{}", std::env::consts::EXE_SUFFIX));
        let pkg_config = pkg_tools.join(format!("pkg-config{}", std::env::consts::EXE_SUFFIX));
        let rustc = tools.join(format!("rustc{}", std::env::consts::EXE_SUFFIX));
        for (path, bytes) in [
            (&cargo, b"retained Cargo".as_slice()),
            (&cmake, b"retained cmake".as_slice()),
            (&nasm, b"retained nasm".as_slice()),
            (&pkg_config, b"retained pkg-config".as_slice()),
            (&rustc, b"retained rustc".as_slice()),
        ] {
            fs::write(path, bytes).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;

                let mut permissions = path.metadata().unwrap().permissions();
                permissions.set_mode(0o755);
                fs::set_permissions(path, permissions).unwrap();
            }
        }
        Self {
            root: root.canonicalize().unwrap(),
            cargo_home: cargo_home.canonicalize().unwrap(),
            cargo_target_root: cargo_target_root.canonicalize().unwrap(),
            cargo: cargo.canonicalize().unwrap(),
            cmake: cmake.canonicalize().unwrap(),
            host_path: std::env::join_paths([&asm_tools, &build_tools]).unwrap(),
            nasm: nasm.canonicalize().unwrap(),
            pkg_config: pkg_config.canonicalize().unwrap(),
            rustc: rustc.canonicalize().unwrap(),
            scenario_root: scenario_root.canonicalize().unwrap(),
            workspace_root: workspace_root.canonicalize().unwrap(),
        }
    }
}

impl Drop for TestRoot {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}

pub(super) fn capability_free_decision() -> CapabilityExecutionDecision {
    let execution_id =
        ScenarioExecutionId::ordinary(GherkinScenarioId::parse("cargo-process-adapter-test-001").unwrap());
    CapabilityExecutionDecision::for_test(execution_id, Vec::new())
}

pub(super) fn install(
    fixture: &TestRoot,
    decision: &CapabilityExecutionDecision,
    resources: &mut ScenarioAdapterResources,
) -> CargoProcessAdapter {
    CargoProcessAdapter::install_retained(
        ClockControl::None,
        RandomnessControl::None,
        &fixture.workspace_root,
        &fixture.scenario_root,
        decision,
        resources,
        fixture.cargo_home.clone(),
        Some(fixture.cargo_target_root.clone()),
        Some("0".to_owned()),
        fixture.cargo.clone(),
        fixture.rustc.clone(),
        fixture.pkg_config.clone(),
        Some(&fixture.host_path),
    )
    .unwrap()
}

pub(super) fn assert_credential_files_rejected(
    fixture: &TestRoot,
    decision: &CapabilityExecutionDecision,
    resources: &mut ScenarioAdapterResources,
) {
    let scenario_cargo_home = fixture.scenario_root.join(SCENARIO_CARGO_HOME_NAME);
    fs::create_dir_all(&scenario_cargo_home).unwrap();
    for file_name in ["credentials", "credentials.toml"] {
        let credentials = scenario_cargo_home.join(file_name);
        fs::write(&credentials, b"[registry]\ntoken = \"secret\"\n").unwrap();
        let error = CargoProcessAdapter::install_retained(
            ClockControl::None,
            RandomnessControl::None,
            &fixture.workspace_root,
            &fixture.scenario_root,
            decision,
            resources,
            fixture.cargo_home.clone(),
            Some(fixture.cargo_target_root.clone()),
            Some("0".to_owned()),
            fixture.cargo.clone(),
            fixture.rustc.clone(),
            fixture.pkg_config.clone(),
            Some(&fixture.host_path),
        )
        .unwrap_err();
        assert!(error.contains("ambient Cargo credentials"), "{error}");
        fs::remove_file(credentials).unwrap();
    }
}

pub(super) fn command_env<'a>(command: &'a Command, name: &str) -> Option<&'a OsStr> {
    command
        .get_envs()
        .find_map(|(key, value)| (key == OsStr::new(name)).then_some(value).flatten())
}

pub(super) fn command_args(command: &Command) -> Vec<OsString> {
    command.get_args().map(OsStr::to_os_string).collect()
}
