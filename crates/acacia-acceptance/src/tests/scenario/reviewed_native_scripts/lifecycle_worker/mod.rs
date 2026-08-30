use std::{
    fs::OpenOptions,
    io::Write as _,
    path::{Path, PathBuf},
};

use acacia_asset::hash_bytes;
use acacia_node::parse_node_file;

use super::{
    artifact::{
        NativeCodeArtifact, NativeLifecycleArtifact, NativeRuntimeArtifact, NativeTeardownArtifact,
        NativeWorkerArtifact, NativeWorkerCase, RESULT_FILE, RESULT_SCHEMA, RESULT_VERSION,
        WORKER_PLUGIN_ENV, WORKER_PROBE_ENV, WORKER_RESULT_ENV, WORKER_ROOT_ENV,
    },
    fixture::NativeScriptProbeLibrary,
    lifecycle::{LIFECYCLE_WORLD, SCRIPTED_CHILD_ID},
};
use crate::{
    bounded_file::read_bounded_nofollow_regular_file,
    executable_artifact::capture::MAX_EXECUTABLE_BYTES, scenario::fixed_timestep_seconds,
    ClockControl, FixedTimestep, RandomnessControl, RuntimePlayAdapter,
};

const PROBE_CRATE_NAME: &str = "acacia-acceptance-native-script-probe";

pub(in crate::scenario) fn run_lifecycle_worker() -> Result<(), String> {
    let project_root = canonical_directory(
        required_path(WORKER_ROOT_ENV, "native worker project root")?,
        "native worker project root",
    )?;
    let scenario_root = project_root
        .parent()
        .ok_or_else(|| "native worker project root has no owner directory".to_owned())?
        .to_owned();
    let result_path = required_path(WORKER_RESULT_ENV, "native worker result")?;
    if result_path != project_root.join(RESULT_FILE) {
        return Err(format!(
            "native worker result path {} is not the reviewed project-owned path {}",
            result_path.display(),
            project_root.join(RESULT_FILE).display()
        ));
    }
    let plugin_root = canonical_directory(
        required_path(WORKER_PLUGIN_ENV, "native worker plugin root")?,
        "native worker plugin root",
    )?;
    if !plugin_root.starts_with(&scenario_root) || plugin_root.starts_with(&project_root) {
        return Err(format!(
            "native worker plugin root {} is not scenario-owned outside project {}",
            plugin_root.display(),
            project_root.display()
        ));
    }
    let probe_path = canonical_file(
        required_path(WORKER_PROBE_ENV, "native worker probe")?,
        "native worker probe",
    )?;
    let expected_probe = plugin_root
        .join("target")
        .join("debug")
        .join(acacia_dylib::dylib_filename(PROBE_CRATE_NAME));
    if probe_path != expected_probe {
        return Err(format!(
            "native worker probe {} is not the staged plugin output {}",
            probe_path.display(),
            expected_probe.display()
        ));
    }

    let worker = capture_code_artifact(
        std::env::current_exe()
            .map_err(|error| format!("resolve native worker executable: {error}"))?,
        "native worker executable",
    )?;
    let probe = capture_code_artifact(probe_path.clone(), "native-script probe")?;
    let probe_library = NativeScriptProbeLibrary::load(&probe_path)?;
    probe_library.reset()?;

    let timestep = FixedTimestep::parse("1/60").map_err(|error| error.to_string())?;
    let fixed_timestep_seconds = fixed_timestep_seconds(timestep)?;
    let mut runtime = RuntimePlayAdapter::install(
        ClockControl::Fixed(timestep),
        RandomnessControl::None,
        &project_root,
        &scenario_root,
    )?;
    let authored = parse_node_file(LIFECYCLE_WORLD)
        .map_err(|error| format!("parse reviewed native lifecycle world: {error}"))?;
    let entered = runtime
        .enter(&authored)
        .map_err(|error| format!("enter reviewed native lifecycle: {error}"))?;
    let first = runtime
        .step(1)
        .map_err(|error| format!("run reviewed native lifecycle frame one: {error}"))?;
    let completed = runtime
        .step(1)
        .map_err(|error| format!("run reviewed native lifecycle frame two: {error}"))?;
    if entered.frame != 0 || first.frame != 1 || completed.frame != 2 {
        return Err(format!(
            "native lifecycle frame sequence was {}, {}, {}; expected 0, 1, 2",
            entered.frame, first.frame, completed.frame
        ));
    }
    let snapshot = runtime
        .snapshot()
        .map_err(|error| format!("snapshot reviewed native lifecycle: {error}"))?;
    let scripted_entity_count = snapshot
        .nodes
        .iter()
        .filter(|node| node.id.to_string() == SCRIPTED_CHILD_ID)
        .count() as u64;
    let trace = super::fixture::trace_projection(&probe_library.trace()?);
    runtime
        .exit()
        .map_err(|error| format!("exit reviewed native lifecycle: {error}"))?;
    drop(runtime);

    let artifact = NativeWorkerArtifact {
        schema: RESULT_SCHEMA.to_owned(),
        version: RESULT_VERSION,
        case: NativeWorkerCase::Lifecycle,
        worker,
        probe,
        abi_marker: acacia_script_cs::acacia_ffi_main_program_marker(),
        runtime: NativeRuntimeArtifact {
            fixed_timestep_seconds_bits: fixed_timestep_seconds.to_bits(),
            entered_frame: entered.frame,
            completed_frame: completed.frame,
        },
        result: NativeLifecycleArtifact {
            trace,
            scripted_entity_count,
        },
        teardown: NativeTeardownArtifact { play_exited: true },
    };
    publish_result(&result_path, &artifact)
}

fn required_path(variable: &str, label: &str) -> Result<PathBuf, String> {
    let value = std::env::var_os(variable)
        .ok_or_else(|| format!("{label} environment `{variable}` is absent"))?;
    if value.is_empty() {
        return Err(format!("{label} environment `{variable}` is empty"));
    }
    let path = PathBuf::from(value);
    if !path.is_absolute() {
        return Err(format!(
            "{label} environment `{variable}` is not absolute: {}",
            path.display()
        ));
    }
    Ok(path)
}

fn canonical_directory(path: PathBuf, label: &str) -> Result<PathBuf, String> {
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("canonicalize {label} {}: {error}", path.display()))?;
    if !canonical.is_dir() {
        return Err(format!(
            "{label} {} is not a directory",
            canonical.display()
        ));
    }
    Ok(canonical)
}

fn canonical_file(path: PathBuf, label: &str) -> Result<PathBuf, String> {
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("canonicalize {label} {}: {error}", path.display()))?;
    if !canonical.is_file() {
        return Err(format!("{label} {} is not a file", canonical.display()));
    }
    Ok(canonical)
}

fn capture_code_artifact(path: PathBuf, label: &str) -> Result<NativeCodeArtifact, String> {
    let path = canonical_file(path, label)?;
    let bytes = read_bounded_nofollow_regular_file(&path, label, MAX_EXECUTABLE_BYTES, None)
        .map_err(|error| error.to_string())?;
    if bytes.is_empty() {
        return Err(format!("{label} {} is empty", path.display()));
    }
    let path_text = path
        .to_str()
        .ok_or_else(|| format!("{label} path is not exact UTF-8: {}", path.display()))?;
    Ok(NativeCodeArtifact {
        path: path_text.to_owned(),
        byte_length: bytes.len() as u64,
        sha256: hash_bytes(&bytes).to_string(),
    })
}

fn publish_result(path: &Path, artifact: &NativeWorkerArtifact) -> Result<(), String> {
    require_absent(path)?;
    let bytes = serde_json::to_vec(artifact)
        .map_err(|error| format!("serialize canonical native worker result: {error}"))?;
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;

        options.custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW);
    }
    let mut file = options
        .open(path)
        .map_err(|error| format!("create native worker result {}: {error}", path.display()))?;
    file.write_all(&bytes)
        .map_err(|error| format!("write native worker result {}: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("sync native worker result {}: {error}", path.display()))
}

fn require_absent(path: &Path) -> Result<(), String> {
    match path.symlink_metadata() {
        Ok(_) => Err(format!(
            "native worker result already exists at {}",
            path.display()
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!(
            "inspect native worker result {}: {error}",
            path.display()
        )),
    }
}
