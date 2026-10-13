use std::{
    ffi::OsStr,
    fs,
    io::{Cursor, Read as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{atomic::AtomicBool, Arc},
};

use acacia_test::{
    SourceLocation, TestDescriptor, TestHost, TestLanguage, TestOptions, TestPresentation,
    TestResult,
};
use acacia_test_runner::{run_image_case, TestImage, TestTarget};
use acacia_validation::{
    target_runtime::{
        TargetRuntimeFileIdentity, TargetRuntimeRequest, TargetRuntimeResult,
        TargetRuntimeWorldProjection, CONTROLLED_FRAME_COUNT, PROBE_BUNDLE_ID, PROBE_TEST_ID,
        PROTOCOL_VERSION, RESULT_SCHEMA,
    },
    EvidenceDigest,
};

const WORLD_OBSERVATION: &str = "target-runtime-world";
// Allows for a first install and ARM translation on the device.
const CASE_TIMEOUT_MS: u64 = 600_000;
// JSON escapes a control character as six bytes, so the kept part of a launch
// error serializes to at most 48 KiB, leaving room in RESULT_LIMIT for the rest.
const LAUNCH_ERROR_LIMIT: usize = 8 * 1024;

/// Launches the probe case from the request's package and reports what ran.
/// The result echoes the request; a launched identity stays empty until the
/// runner has read the bytes it hands to the device.
pub(crate) fn run(request: &TargetRuntimeRequest, work: &Path) -> TargetRuntimeResult {
    let mut result = TargetRuntimeResult {
        schema: RESULT_SCHEMA.to_owned(),
        version: PROTOCOL_VERSION,
        target: request.target.clone(),
        probe_id: request.probe_id.clone(),
        device_id: request.device_id.clone(),
        timestep_seconds_bits: request.timestep_seconds_bits,
        launch_error: None,
        frame_count: 0,
        world: TargetRuntimeWorldProjection {
            world_name: String::new(),
            roots: Vec::new(),
        },
        launched_package: identity(&request.package.identity.file_name, &[]),
        launched_executable: identity(&request.executable.identity.file_name, &[]),
    };
    if let Err(error) = launch(request, work, &mut result) {
        result.launch_error = Some(bounded(error));
    }
    result
}

/// Keeps the start of a launch error, which may carry a device's whole
/// diagnostic, and says how many bytes it dropped.
fn bounded(message: String) -> String {
    if message.len() <= LAUNCH_ERROR_LIMIT {
        return message;
    }
    let end = message.floor_char_boundary(LAUNCH_ERROR_LIMIT);
    let dropped = message.len() - end;
    format!("{} [{dropped} more bytes dropped]", &message[..end])
}

fn launch(
    request: &TargetRuntimeRequest,
    work: &Path,
    result: &mut TargetRuntimeResult,
) -> Result<(), String> {
    let target = match request.target.as_str() {
        "android" => TestTarget::Android,
        "ios" => TestTarget::IosSimulator,
        other => return Err(format!("the target-device runner does not run `{other}`")),
    };
    let executable = request.executable.identity.file_name.as_str();
    if Path::new(executable).file_name() != Some(OsStr::new(executable)) {
        return Err(format!("executable name `{executable}` is not a file name"));
    }
    fs::create_dir(work)
        .map_err(|error| format!("create runner directory {}: {error}", work.display()))?;
    let package = Path::new(&request.package.path);
    let package_bytes = read(package, "package")?;
    let package_name = package.file_name().unwrap_or_default().to_string_lossy();
    result.launched_package = identity(&package_name, &package_bytes);
    let (artifact, executable_bytes) = if target == TestTarget::Android {
        let bytes = apk_executable(&package_bytes, executable)?;
        (package.to_owned(), bytes)
    } else {
        extract_app(package, work)?;
        app_executable(work, executable)?
    };
    result.launched_executable = identity(executable, &executable_bytes);
    let image = TestImage {
        target,
        artifact,
        executable: None,
        bundle_id: Some(PROBE_BUNDLE_ID.to_owned()),
    };
    let case = run_image_case(
        &image,
        &descriptor(request.timestep_seconds_bits),
        &request.device_id,
        &work.join("artifacts"),
        Arc::new(AtomicBool::new(false)),
    );
    result.frame_count = case.frames;
    result.world = observed_world(&case)?;
    Ok(())
}

fn descriptor(timestep_seconds_bits: u32) -> TestDescriptor {
    let timestep = f32::from_bits(timestep_seconds_bits);
    TestDescriptor {
        id: PROBE_TEST_ID.to_owned(),
        name: PROBE_TEST_ID
            .rsplit("::")
            .next()
            .unwrap_or(PROBE_TEST_ID)
            .to_owned(),
        language: TestLanguage::Rust,
        source: SourceLocation {
            file: String::new(),
            line: 0,
        },
        options: TestOptions {
            host: TestHost::Player,
            presentation: TestPresentation::Headless,
            frame_delta_secs: timestep,
            fixed_delta_secs: Some(timestep),
            max_frames: CONTROLLED_FRAME_COUNT,
            timeout_ms: CASE_TIMEOUT_MS,
            ..TestOptions::default()
        },
        covers: Vec::new(),
        parameters: Vec::new(),
    }
}

fn observed_world(case: &TestResult) -> Result<TargetRuntimeWorldProjection, String> {
    if !case.passed() {
        return Err(case.failures.first().map_or_else(
            || format!("probe case ended {:?} without a failure", case.status),
            |failure| failure.message.clone(),
        ));
    }
    let mut observations = case
        .observations
        .iter()
        .filter(|observation| observation.name == WORLD_OBSERVATION);
    match (observations.next(), observations.next()) {
        (Some(observation), None) => serde_json::from_value(observation.value.clone())
            .map_err(|error| format!("decode the `{WORLD_OBSERVATION}` observation: {error}")),
        (None, _) => Err(format!(
            "probe case passed without a `{WORLD_OBSERVATION}` observation"
        )),
        (Some(_), Some(_)) => Err(format!(
            "probe case recorded more than one `{WORLD_OBSERVATION}` observation"
        )),
    }
}

/// Reads the executable from the APK's arm64 library directory: AGP may strip
/// native libraries while packaging, so only this copy is the one that runs.
fn apk_executable(package: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let entry = format!("lib/arm64-v8a/{name}");
    let mut archive = zip::ZipArchive::new(Cursor::new(package))
        .map_err(|error| format!("open the APK: {error}"))?;
    let mut file = archive
        .by_name(&entry)
        .map_err(|error| format!("find APK entry {entry}: {error}"))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| format!("read APK entry {entry}: {error}"))?;
    Ok(bytes)
}

fn extract_app(package: &Path, work: &Path) -> Result<(), String> {
    let output = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(package)
        .arg(work)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("run ditto: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "ditto could not extract {} ({}): {}",
            package.display(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Finds the one `.app` bundle in an extracted iOS package and reads the named
/// executable inside it.
fn app_executable(extracted: &Path, name: &str) -> Result<(PathBuf, Vec<u8>), String> {
    let entries = fs::read_dir(extracted)
        .map_err(|error| format!("list {}: {error}", extracted.display()))?;
    let mut apps = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|error| format!("list {}: {error}", extracted.display()))?
            .path();
        if path.extension() == Some(OsStr::new("app")) && path.is_dir() {
            apps.push(path);
        }
    }
    let [app] = <[PathBuf; 1]>::try_from(apps).map_err(|apps| {
        format!(
            "iOS package holds {} .app bundles instead of one",
            apps.len()
        )
    })?;
    let bytes = read(&app.join(name), "executable")?;
    Ok((app, bytes))
}

fn read(path: &Path, label: &str) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("read {label} {}: {error}", path.display()))
}

fn identity(file_name: &str, bytes: &[u8]) -> TargetRuntimeFileIdentity {
    TargetRuntimeFileIdentity {
        file_name: file_name.to_owned(),
        byte_length: bytes.len() as u64,
        digest: EvidenceDigest::from_bytes(bytes),
    }
}

#[cfg(test)]
#[path = "tests/launch/mod.rs"]
mod tests;
