// Gated end-to-end coverage for the desktop NativeAOT scripting payload.
//
// This drives a real host desktop build (`dotnet` + the ILC AOT compiler + a
// nested cargo runtime build), so it is `#[ignore]`d. `cargo test -p
// acacia-build` therefore stays fast by default; the explicit qualification run
// creates an isolated scaffold with the exact required packages.
//
//   cargo test -p acacia-build -- --ignored desktop_nativeaot_payload

/// The known-good stripped `GameAssembly` native library is 13,758,240 B and the
/// whole staged AOT payload is 13,758,472 B. The ceiling sits well above that but
/// far below a self-contained CoreCLR publish (~91 MB of framework assemblies), so
/// a regression that leaves the CoreCLR runtime in an AOT build trips the test
/// instead of drifting silently, while normal payload growth does not.
const DESKTOP_AOT_PAYLOAD_CEILING_BYTES: u64 = 25 * 1024 * 1024;

fn validate_desktop_aot_payload_ceilings(
    library_name: &str,
    library_size: u64,
    total_size: u64,
    entry_count: usize,
) -> Result<(), String> {
    if library_size >= DESKTOP_AOT_PAYLOAD_CEILING_BYTES {
        return Err(format!(
            "native library {library_name} is {library_size} B, at or over the \
             {DESKTOP_AOT_PAYLOAD_CEILING_BYTES} B exclusive ceiling -- a CoreCLR-payload regression?"
        ));
    }
    if total_size >= DESKTOP_AOT_PAYLOAD_CEILING_BYTES {
        return Err(format!(
            "staged AOT payload is {total_size} B across {entry_count} files, at or over the \
             {DESKTOP_AOT_PAYLOAD_CEILING_BYTES} B exclusive ceiling -- a CoreCLR-payload regression?"
        ));
    }
    Ok(())
}

#[test]
fn desktop_nativeaot_payload_ceiling_rejects_library_and_aggregate_boundaries() {
    let last_allowed_byte = DESKTOP_AOT_PAYLOAD_CEILING_BYTES - 1;
    assert!(validate_desktop_aot_payload_ceilings(
        "GameAssembly",
        last_allowed_byte,
        last_allowed_byte,
        1,
    )
    .is_ok());

    let library_error = validate_desktop_aot_payload_ceilings(
        "GameAssembly",
        DESKTOP_AOT_PAYLOAD_CEILING_BYTES,
        DESKTOP_AOT_PAYLOAD_CEILING_BYTES,
        1,
    )
    .unwrap_err();
    assert!(library_error.contains("native library GameAssembly"));

    let total_error = validate_desktop_aot_payload_ceilings(
        "GameAssembly",
        2 * 1024 * 1024,
        DESKTOP_AOT_PAYLOAD_CEILING_BYTES,
        6,
    )
    .unwrap_err();
    assert!(total_error.contains("staged AOT payload"));
    assert!(total_error.contains("across 6 files"));
}

#[test]
#[ignore = "builds an isolated desktop NativeAOT product end-to-end (dotnet + ILC)"]
fn desktop_nativeaot_payload_is_a_single_native_library_without_runtimeconfig() {
    // NativeAOT (ILC) emits native code for the host OS only, so this can only
    // exercise the host desktop target. `detect_native_host` returns `Some` only
    // for a desktop platform whose architecture matches the build host (device and
    // web targets are never a native host). This is an explicit opt-in
    // qualification gate, so an unsupported host is unavailable evidence and
    // must fail rather than report a passing test that built nothing.
    let host = TargetPlatform::detect_native_host()
        .expect("desktop NativeAOT qualification requires a native desktop host");

    let project = tempfile::tempdir().expect("create isolated NativeAOT project root");
    let project_dir = project.path().join("nativeaot-payload");
    acacia_project::scaffold::create_project_with_packages(
        &project_dir,
        "nativeaot-payload",
        acacia_project::scaffold::PackageScaffoldOptions {
            engine_packages: vec![
                "acacia-script-cs".to_string(),
                "acacia-platform-build".to_string(),
                host_platform_package(host).to_string(),
            ],
            skip_git_init: true,
            ..acacia_project::scaffold::PackageScaffoldOptions::default()
        },
    )
    .expect("scaffold isolated NativeAOT qualification project");

    // Build the host desktop RELEASE scripts through NativeAOT via the same
    // `--managed-mode nativeaot` override the CLI exposes. Release (not dev) is
    // required for the runtime to be selectable at all; the resolved managed
    // payload is byte-identical under `dist`, which only changes the native
    // runtime's cargo profile.
    cmd_build_with_options(
        &project_dir,
        BuildProfile::Release,
        host,
        ImportRole::Client,
        BuildOptions {
            managed_mode: Some(ManagedRuntimeRequest::NativeAot),
            ..BuildOptions::default()
        },
    )
    .expect("desktop NativeAOT build should succeed");

    // Staged payload lives at build/<target>/<profile>/linked/scripts (build_dir is
    // keyed by TargetPlatform::as_str, which equals the rust target triple for
    // desktop hosts).
    let scripts_dir = project_dir
        .join("builds")
        .join(host.as_str())
        .join(BuildProfile::Release.cargo_profile())
        .join("linked")
        .join("scripts");
    assert!(
        scripts_dir.is_dir(),
        "staged scripts payload missing at {}",
        scripts_dir.display()
    );

    let mut entries: Vec<(String, u64)> = Vec::new();
    for entry in std::fs::read_dir(&scripts_dir).expect("read staged scripts payload") {
        let entry = entry.expect("scripts payload dir entry");
        let name = entry.file_name().to_string_lossy().into_owned();
        let size = entry.metadata().expect("payload entry metadata").len();
        entries.push((name, size));
    }
    let names = || {
        entries
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>()
    };

    // (1) AOT-detection signal: NO `*.runtimeconfig.json`. `load_managed_scripts`
    // in crates/acacia-runtime/src/managed_scripts.rs hosts CoreCLR the instant it
    // finds a runtime config and otherwise falls through to the NativeAOT loader,
    // so the absence of one is exactly what boots this payload in AOT mode.
    assert!(
        !entries
            .iter()
            .any(|(name, _)| name.ends_with(".runtimeconfig.json")),
        "AOT payload must stage no *.runtimeconfig.json (its absence is the runtime's \
         AOT-detection signal); staged: {:?}",
        names()
    );

    // (2) No CoreCLR framework: a self-contained CoreCLR publish stages the CoreCLR
    // host and the core library; neither may appear in an AOT payload.
    for forbidden in [
        "libcoreclr.dylib",
        "libcoreclr.so",
        "coreclr.dll",
        "System.Private.CoreLib.dll",
    ] {
        assert!(
            !entries.iter().any(|(name, _)| name == forbidden),
            "AOT payload must not contain the CoreCLR runtime file {forbidden}; staged: {:?}",
            names()
        );
    }

    // (3) Exactly one native shared library — the ILC-compiled GameAssembly — of a
    // sane stripped size: well above a stub, well below the CoreCLR payload. This is
    // the single-native-dylib shape the AOT loader dlopen's.
    let lib_ext = native_library_extension(host);
    let libraries: Vec<&(String, u64)> = entries
        .iter()
        .filter(|(name, _)| {
            std::path::Path::new(name)
                .extension()
                .and_then(|ext| ext.to_str())
                == Some(lib_ext)
        })
        .collect();
    assert_eq!(
        libraries.len(),
        1,
        "AOT payload must stage exactly one native .{lib_ext} library; staged: {:?}",
        names()
    );
    let (lib_name, lib_size) = libraries[0];
    assert!(
        *lib_size > 1024 * 1024,
        "native library {lib_name} is {lib_size} B, too small to be the ILC-compiled payload"
    );
    // (4) Runtime metadata staged next to the library so the loader can bind the
    // ECS field map (field_map.bin is exported as ACACIA_MANAGED_FIELD_MAP_PATH).
    for required in managed_metadata::RUNTIME_METADATA_ARTIFACTS {
        assert!(
            entries.iter().any(|(name, _)| name == required),
            "AOT payload must stage runtime metadata {required}; staged: {:?}",
            names()
        );
    }

    // (5) Whole-payload ceiling: catches framework or debug bloat beyond the lib.
    let total = entries
        .iter()
        .try_fold(0_u64, |total, (_, size)| total.checked_add(*size))
        .expect("staged AOT payload size must fit in u64");
    validate_desktop_aot_payload_ceilings(lib_name, *lib_size, total, entries.len())
        .unwrap_or_else(|message| panic!("{message}"));

    eprintln!(
        "desktop NativeAOT payload OK: {lib_name} = {lib_size} B, total {total} B across {} files",
        entries.len()
    );
}

fn host_platform_package(host: TargetPlatform) -> &'static str {
    match host {
        TargetPlatform::Windows => "acacia-platform-windows",
        TargetPlatform::MacOS => "acacia-platform-macos",
        TargetPlatform::Linux => "acacia-platform-linux",
        TargetPlatform::SteamOS => "acacia-platform-steamos",
        TargetPlatform::Fedora => "acacia-platform-fedora",
        TargetPlatform::Ubuntu => "acacia-platform-ubuntu",
        TargetPlatform::Android
        | TargetPlatform::Ios
        | TargetPlatform::IosSimulator
        | TargetPlatform::Web
        | TargetPlatform::Bare => {
            unreachable!("NativeAOT qualification accepts desktop hosts only")
        }
    }
}

/// Dynamic-library extension for the host desktop platform's ILC output.
fn native_library_extension(host: TargetPlatform) -> &'static str {
    match host {
        TargetPlatform::Windows => "dll",
        TargetPlatform::MacOS => "dylib",
        // Linux desktop family (Linux/SteamOS/Fedora/Ubuntu).
        _ => "so",
    }
}
