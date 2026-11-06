use std::{
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

use acacia_validation::{
    EvidenceDigest,
    target_runtime::{
        CONTROLLED_FRAME_COUNT, PROTOCOL_VERSION, REQUEST_SCHEMA, TargetRuntimeFileIdentity,
        TargetRuntimeInputArtifact, TargetRuntimeRequest, TargetRuntimeResult,
        TargetRuntimeWorldProjection,
    },
};

#[test]
fn misuse_exits_two_without_writing_a_result() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let valid = request(root, "android", &write(root, "probe.apk", b"package"));
    let request_path = root.join("request.json");
    let result_path = root.join("result.json");
    let (request_flag, result_flag) = (OsStr::new("--request"), OsStr::new("--result"));
    let arguments = [
        request_flag,
        request_path.as_os_str(),
        result_flag,
        result_path.as_os_str(),
    ];

    for misuse in [
        &[][..],
        &arguments[..2],
        &[arguments[2], arguments[3], arguments[0], arguments[1]][..],
        &[&arguments[..], &[OsStr::new("--verbose")][..]].concat()[..],
    ] {
        assert_misuse(root, misuse, "usage:");
    }
    assert_misuse(root, &arguments, "read request");

    let mut oversized = serde_json::to_vec(&valid).unwrap();
    oversized.resize(64 * 1024 + 1, b' ');
    fs::write(&request_path, oversized).unwrap();
    assert_misuse(root, &arguments, "larger than 65536 bytes");
    fs::write(&request_path, b"{").unwrap();
    assert_misuse(root, &arguments, "parse request");
    let frames = CONTROLLED_FRAME_COUNT + 1;
    let invalid = TargetRuntimeRequest {
        controlled_frame_count: frames,
        ..valid.clone()
    };
    fs::write(&request_path, serde_json::to_vec(&invalid).unwrap()).unwrap();
    assert_misuse(root, &arguments, &format!("controls {frames} frames"));

    fs::write(&request_path, serde_json::to_vec(&valid).unwrap()).unwrap();
    fs::write(&result_path, b"claimed").unwrap();
    let output = run(root, &arguments, &[]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(
        stderr(&output).contains("claim result"),
        "{}",
        stderr(&output)
    );
    assert_eq!(fs::read(&result_path).unwrap(), b"claimed");
    assert!(!root.join("target-runtime-runner").exists());
}

#[test]
fn an_unsupported_target_becomes_a_canonical_result_with_a_launch_error() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let request = request(root, "windows", &write(root, "probe.zip", b"package"));

    let result = run_request(root, &request, &[]);
    let error = result.launch_error.as_deref().unwrap();
    assert!(error.contains("`windows`"), "{error}");
    assert_eq!(result.frame_count, 0);
    assert_eq!(result.world, empty_world());
    assert_eq!(result.launched_package, unread("probe.zip"));
    assert_eq!(result.launched_executable, unread("libprobe.so"));
}

#[cfg(unix)]
#[test]
fn a_failed_install_becomes_a_result_with_a_launch_error() {
    use std::{io::Write as _, os::unix::fs::PermissionsExt as _};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let tools = root.join("tools");
    fs::create_dir(&tools).unwrap();
    let adb = tools.join("adb");
    fs::write(
        &adb,
        include_str!("../../../acacia-test-runner/src/device/fixtures/adb.sh"),
    )
    .unwrap();
    fs::set_permissions(&adb, fs::Permissions::from_mode(0o755)).unwrap();
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    writer
        .start_file("lib/arm64-v8a/libprobe.so", options)
        .unwrap();
    writer.write_all(b"arm64 executable").unwrap();
    let apk = writer.finish().unwrap().into_inner();
    let package = write(root, "probe.apk", &apk);
    let request = request(root, "android", &package);
    let mut paths = vec![tools.clone()];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    let path = std::env::join_paths(paths).unwrap();

    let result = run_request(
        root,
        &request,
        &[
            ("PATH", path.as_os_str()),
            ("DEVICE_FIXTURE", tools.as_os_str()),
            ("DEVICE_MODE", OsStr::new("install-failure")),
        ],
    );
    let error = result.launch_error.as_deref().unwrap();
    assert!(error.contains("adb: failed to install"), "{error}");
    assert_eq!(result.frame_count, 0);
    assert_eq!(result.world, empty_world());
    assert_eq!(result.launched_package, request.package.identity);
    assert_eq!(result.launched_executable, request.executable.identity);
}

fn run_request(
    root: &Path,
    request: &TargetRuntimeRequest,
    environment: &[(&str, &OsStr)],
) -> TargetRuntimeResult {
    let request_path = root.join("request.json");
    let result_path = root.join("result.json");
    fs::write(&request_path, serde_json::to_vec(request).unwrap()).unwrap();
    let output = run(
        root,
        &[
            OsStr::new("--request"),
            request_path.as_os_str(),
            OsStr::new("--result"),
            result_path.as_os_str(),
        ],
        environment,
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let bytes = fs::read(&result_path).unwrap();
    let result = serde_json::from_slice::<TargetRuntimeResult>(&bytes).unwrap();
    result.validate_protocol().unwrap();
    let canonical = serde_json::to_vec(&result).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&canonical),
        String::from_utf8_lossy(&bytes),
        "the result is not canonical JSON"
    );
    assert_eq!(
        (
            result.target.as_str(),
            result.probe_id.as_str(),
            result.device_id.as_str(),
            result.timestep_seconds_bits,
        ),
        (
            request.target.as_str(),
            request.probe_id.as_str(),
            request.device_id.as_str(),
            request.timestep_seconds_bits,
        )
    );
    result
}

fn assert_misuse(root: &Path, arguments: &[&OsStr], message: &str) {
    let output = run(root, arguments, &[]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(stderr(&output).contains(message), "{}", stderr(&output));
    assert!(!root.join("result.json").exists());
}

fn run(root: &Path, arguments: &[&OsStr], environment: &[(&str, &OsStr)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_acacia-target-device-runner"));
    command
        .current_dir(root)
        .stdin(Stdio::null())
        .args(arguments)
        .envs(environment.iter().copied());
    acacia_process_supervisor::run_captured(
        &mut command,
        "acacia-target-device-runner",
        Some(Instant::now() + Duration::from_secs(60)),
        &|| false,
    )
    .unwrap_or_else(|error| panic!("{error}"))
}

fn request(root: &Path, target: &str, package: &Path) -> TargetRuntimeRequest {
    let executable = write(root, "libprobe.so", b"arm64 executable");
    TargetRuntimeRequest {
        schema: REQUEST_SCHEMA.to_owned(),
        version: PROTOCOL_VERSION,
        target: target.to_owned(),
        probe_id: "target-runtime-probe".to_owned(),
        device_id: "fixture-device".to_owned(),
        timestep_seconds_bits: (1.0_f32 / 60.0).to_bits(),
        controlled_frame_count: CONTROLLED_FRAME_COUNT,
        package: input(package),
        executable: input(&executable),
    }
}

fn input(path: &Path) -> TargetRuntimeInputArtifact {
    let bytes = fs::read(path).unwrap();
    TargetRuntimeInputArtifact {
        path: path.to_str().unwrap().to_owned(),
        identity: TargetRuntimeFileIdentity {
            file_name: path.file_name().unwrap().to_str().unwrap().to_owned(),
            byte_length: bytes.len() as u64,
            digest: EvidenceDigest::from_bytes(&bytes),
        },
    }
}

fn write(root: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = root.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn unread(file_name: &str) -> TargetRuntimeFileIdentity {
    TargetRuntimeFileIdentity {
        file_name: file_name.to_owned(),
        byte_length: 0,
        digest: EvidenceDigest::from_bytes(&[]),
    }
}

fn empty_world() -> TargetRuntimeWorldProjection {
    TargetRuntimeWorldProjection {
        world_name: String::new(),
        roots: Vec::new(),
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}
