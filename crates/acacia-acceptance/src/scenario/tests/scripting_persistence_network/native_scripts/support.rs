use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

use acacia_dylib::DynamicLibrary;
use acacia_script_rs::{NativeScriptRegistry, ScriptsManifestFn, SCRIPTS_MANIFEST_SYMBOL};

use super::super::super::{unique_feature_directory, ScenarioProcessRegistry, ScenarioScope};

const BUILD_TIMEOUT: Duration = Duration::from_secs(300);
const PROBE_CRATE_NAME: &str = "acacia-acceptance-native-script-probe";
const PROBE_RESET_SYMBOL: &[u8] = b"acacia_acceptance_native_script_probe_reset\0";
const PROBE_TRACE_EVENT_SYMBOL: &[u8] = b"acacia_acceptance_native_script_probe_trace_event\0";
const PROBE_TRACE_LEN_SYMBOL: &[u8] = b"acacia_acceptance_native_script_probe_trace_len\0";

pub(super) const PROBE_SCRIPT_NAME: &str = "acacia_acceptance_native_script_probe::LifecycleProbe";
pub(super) const TRACE_ATTACH: u8 = 1;
pub(super) const TRACE_UPDATE_1: u8 = 2;
pub(super) const TRACE_UPDATE_2: u8 = 3;
pub(super) const TRACE_DESTROY: u8 = 4;

pub(super) struct BuiltNativeScriptProbe {
    dylib_path: PathBuf,
    plugin_root: PathBuf,
}

impl BuiltNativeScriptProbe {
    pub(super) fn dylib_path(&self) -> &Path {
        &self.dylib_path
    }

    pub(super) fn plugin_root(&self) -> &Path {
        &self.plugin_root
    }
}

pub(super) fn build_probe_for_scope(
    scope: &mut ScenarioScope,
    scenario_root: &Path,
) -> BuiltNativeScriptProbe {
    build_probe(scope.processes_mut(), scenario_root)
}

pub(super) struct StandaloneProbeBuild {
    processes: ScenarioProcessRegistry,
    root: PathBuf,
    probe: Option<BuiltNativeScriptProbe>,
    finished: bool,
}

impl StandaloneProbeBuild {
    pub(super) fn new() -> Self {
        let root = unique_feature_directory();
        fs::create_dir_all(&root).expect("standalone native-script probe root must be created");
        let mut processes = ScenarioProcessRegistry::default();
        let probe = build_probe(&mut processes, &root);
        Self {
            processes,
            root,
            probe: Some(probe),
            finished: false,
        }
    }

    pub(super) fn probe(&self) -> &BuiltNativeScriptProbe {
        self.probe
            .as_ref()
            .expect("standalone native-script probe must remain available before finish")
    }

    pub(super) fn finish(mut self) {
        self.probe.take();
        let terminate = self.processes.terminate_all();
        assert!(
            terminate.failures.is_empty(),
            "terminate native-script probe build failed: {:?}",
            terminate.failures
        );
        let reap = self.processes.reap_all();
        assert!(
            reap.failures.is_empty(),
            "reap native-script probe build failed: {:?}",
            reap.failures
        );
        assert!(
            self.processes.all_reaped(),
            "native-script probe build containment must be fully reaped"
        );
        fs::remove_dir_all(&self.root)
            .expect("standalone native-script probe root must be removable after reaping");
        self.finished = true;
    }
}

impl Drop for StandaloneProbeBuild {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.probe.take();
        if self.processes.emergency_cleanup() {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

fn build_probe(
    processes: &mut ScenarioProcessRegistry,
    owner_root: &Path,
) -> BuiltNativeScriptProbe {
    let fixture_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("test-support")
        .join("native-script-probe");
    let target_root = owner_root.join("native-script-probe-target");
    let log_root = owner_root.join("native-script-probe-build-logs");
    fs::create_dir_all(&target_root).expect("native-script probe target root must be created");
    fs::create_dir_all(&log_root).expect("native-script probe log root must be created");

    let stdout_path = log_root.join("stdout.log");
    let stderr_path = log_root.join("stderr.log");
    let stdout = File::create(&stdout_path).expect("probe build stdout file must be created");
    let stderr = File::create(&stderr_path).expect("probe build stderr file must be created");
    let mut command = Command::new(env!("CARGO"));
    command
        .args(["build", "--locked", "--jobs", "4"])
        .current_dir(&fixture_root)
        .env("CARGO_TARGET_DIR", &target_root)
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr));

    let process = processes
        .spawn("native-script-probe-build", &mut command)
        .expect("native-script probe Cargo build must spawn in scenario containment");
    let status = processes
        .wait_for_exit(process, BUILD_TIMEOUT)
        .expect("native-script probe Cargo build must finish within its timeout");
    assert!(
        status.success(),
        "native-script probe Cargo build failed with {status}\nstdout:\n{}\nstderr:\n{}",
        fs::read_to_string(&stdout_path).unwrap_or_default(),
        fs::read_to_string(&stderr_path).unwrap_or_default(),
    );

    let file_name = acacia_dylib::dylib_filename(PROBE_CRATE_NAME);
    let built_dylib = target_root.join("debug").join(&file_name);
    assert!(
        built_dylib.is_file(),
        "native-script probe build did not produce {}",
        built_dylib.display()
    );

    let plugin_root = owner_root.join("native-script-probe-plugin");
    let plugin_output_root = plugin_root.join("target").join("debug");
    fs::create_dir_all(&plugin_output_root)
        .expect("native-script probe plugin output root must be created");
    fs::copy(
        fixture_root.join("Cargo.toml"),
        plugin_root.join("Cargo.toml"),
    )
    .expect("native-script probe manifest must be staged for RuntimePlay discovery");
    let staged_dylib = plugin_output_root.join(file_name);
    fs::copy(&built_dylib, &staged_dylib)
        .expect("native-script probe dylib must be staged for RuntimePlay discovery");

    BuiltNativeScriptProbe {
        dylib_path: staged_dylib,
        plugin_root,
    }
}

pub(super) struct NativeScriptProbeLibrary {
    library: DynamicLibrary,
}

impl NativeScriptProbeLibrary {
    pub(super) fn load(path: &Path) -> Self {
        // SAFETY: this is the acceptance-owned cdylib fixture built from the
        // checked-in source above. The handle stays alive while any resolved
        // function or manifest thunk can be used.
        let library =
            unsafe { DynamicLibrary::load(path) }.expect("native-script probe dylib must load");
        Self { library }
    }

    pub(super) fn reset(&self) {
        // SAFETY: the fixture exports this exact zero-argument reset function.
        let reset = unsafe {
            self.library
                .symbol_value::<extern "C" fn()>(PROBE_RESET_SYMBOL)
        }
        .expect("native-script probe reset symbol must resolve");
        reset();
    }

    pub(super) fn trace(&self) -> Vec<u8> {
        // SAFETY: both requested signatures exactly match the fixture exports.
        let len = unsafe {
            self.library
                .symbol_value::<extern "C" fn() -> usize>(PROBE_TRACE_LEN_SYMBOL)
        }
        .expect("native-script probe trace-length symbol must resolve");
        let event = unsafe {
            self.library
                .symbol_value::<extern "C" fn(usize) -> u8>(PROBE_TRACE_EVENT_SYMBOL)
        }
        .expect("native-script probe trace-event symbol must resolve");
        (0..len()).map(|index| event(index)).collect()
    }

    pub(super) fn register_manifest(&self, registry: &mut NativeScriptRegistry) {
        // SAFETY: `_acacia_scripts` is emitted by `export_scripts!` with the
        // declared `ScriptsManifestFn` ABI. The fixture library and its static
        // records outlive `registry` and the world that consumes its thunks.
        let getter = unsafe {
            self.library
                .symbol_value::<ScriptsManifestFn>(SCRIPTS_MANIFEST_SYMBOL)
        }
        .expect("native-script probe manifest symbol must resolve");
        // SAFETY: the derive-emitted getter returns its static manifest.
        let manifest = unsafe { getter() };
        assert!(
            !manifest.is_null(),
            "native-script probe manifest must not be null"
        );
        // SAFETY: the pointer references the fixture's static manifest and the
        // loaded library remains alive for every subsequent thunk invocation.
        unsafe { registry.register_manifest(&*manifest, None) }
            .expect("native-script probe manifest must register");
    }
}
