use std::io::Write as _;

use acacia_validation::target_runtime::RESULT_LIMIT;

use super::*;

#[test]
fn the_apk_executable_is_the_arm64_library_entry() {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (entry, bytes) in [
        ("lib/x86_64/libprobe.so", &b"x86_64"[..]),
        ("lib/arm64-v8a/libprobe.so", &b"arm64"[..]),
        ("classes.dex", &b"dex"[..]),
    ] {
        writer.start_file(entry, options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    let package = writer.finish().unwrap().into_inner();

    assert_eq!(apk_executable(&package, "libprobe.so").unwrap(), b"arm64");
    let missing = apk_executable(&package, "libother.so").unwrap_err();
    assert!(missing.contains("lib/arm64-v8a/libother.so"), "{missing}");
    assert!(apk_executable(b"not a zip", "libprobe.so").is_err());
}

#[test]
fn the_ios_executable_is_read_from_the_one_extracted_app() {
    let extracted = tempfile::tempdir().unwrap();
    let app = extracted.path().join("Probe.app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("probe"), b"mach-o").unwrap();
    fs::write(app.join("Info.plist"), b"plist").unwrap();
    fs::write(extracted.path().join("notes.app"), b"a file, not a bundle").unwrap();

    let (found, bytes) = app_executable(extracted.path(), "probe").unwrap();
    assert_eq!(found, app);
    assert_eq!(bytes, b"mach-o");
    let missing = app_executable(extracted.path(), "other").unwrap_err();
    assert!(missing.contains("other"), "{missing}");

    fs::create_dir(extracted.path().join("Second.app")).unwrap();
    let ambiguous = app_executable(extracted.path(), "probe").unwrap_err();
    assert!(ambiguous.contains("2 .app bundles"), "{ambiguous}");
}

#[test]
fn the_case_descriptor_runs_the_controlled_frames_at_the_requested_timestep() {
    let timestep = 1.0_f32 / 60.0;
    let descriptor = descriptor(timestep.to_bits());

    assert_eq!(descriptor.id, PROBE_TEST_ID);
    assert_eq!(descriptor.name, "TargetRuntimeProbeCase");
    assert_eq!(descriptor.options.host, TestHost::Player);
    assert_eq!(
        descriptor.options.frame_delta_secs.to_bits(),
        timestep.to_bits()
    );
    assert_eq!(
        descriptor.options.fixed_delta_secs.map(f32::to_bits),
        Some(timestep.to_bits())
    );
    assert_eq!(descriptor.options.max_frames, CONTROLLED_FRAME_COUNT);
    descriptor.validate().unwrap();
}

#[test]
fn a_long_launch_error_keeps_its_start_and_the_result_stays_in_its_limit() {
    let message = "\u{1b}".repeat(100 * 1024);
    let result = TargetRuntimeResult {
        schema: RESULT_SCHEMA.to_owned(),
        version: PROTOCOL_VERSION,
        target: "android".to_owned(),
        probe_id: "target-runtime-probe".to_owned(),
        device_id: "emulator-5554".to_owned(),
        timestep_seconds_bits: (1.0_f32 / 60.0).to_bits(),
        launch_error: Some(bounded(message.clone())),
        frame_count: 0,
        world: TargetRuntimeWorldProjection {
            world_name: String::new(),
            roots: Vec::new(),
        },
        launched_package: identity("probe.apk", &[]),
        launched_executable: identity("libprobe.so", &[]),
    };

    let canonical = serde_json::to_vec(&result).unwrap();
    assert!(
        canonical.len() as u64 <= RESULT_LIMIT,
        "{} bytes",
        canonical.len()
    );
    let error = result.launch_error.unwrap();
    let (kept, note) = error.split_at(LAUNCH_ERROR_LIMIT);
    assert!(
        kept == &message[..LAUNCH_ERROR_LIMIT],
        "the start is not kept"
    );
    assert_eq!(note, " [94208 more bytes dropped]");

    // The cut backs up to a character boundary: a euro sign is three bytes.
    let euros = bounded("€".repeat(LAUNCH_ERROR_LIMIT));
    assert_eq!(
        euros,
        format!("{} [16386 more bytes dropped]", "€".repeat(2730))
    );
}
