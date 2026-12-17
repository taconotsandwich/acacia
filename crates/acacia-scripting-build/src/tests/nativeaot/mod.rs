use super::*;

#[test]
fn nativeaot_project_paths_are_canonical_and_accepted_by_external_tools() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Game.csproj");
    std::fs::write(&path, "<Project />").unwrap();
    let canonical = path.canonicalize().unwrap();
    let resolved = NativeAotBuilder::new(&canonical, Path::new("workspace"), "")
        .resolved_project_path()
        .unwrap();
    assert!(resolved.is_absolute());
    assert_eq!(std::fs::read(&resolved).unwrap(), b"<Project />");
    #[cfg(windows)]
    assert!(!resolved.as_os_str().to_string_lossy().starts_with(r"\\?\"));
    assert_eq!(resolved.canonicalize().unwrap(), canonical);
}

#[test]
fn detect_rid_is_not_unknown() {
    let rid = detect_rid();
    assert_ne!(rid, "unknown", "RID should be detected on this platform");
}

#[test]
fn native_lib_name_from_csproj() {
    let path = Path::new("Acacia.Engine.csproj");
    assert!(
        native_lib_name_candidates(path, "osx-arm64")
            .iter()
            .any(|i| i == "libAcacia.Engine.dylib")
    );
    assert!(
        native_lib_name_candidates(path, "linux-x64")
            .iter()
            .any(|i| i == "libAcacia.Engine.so")
    );
}

#[test]
fn native_lib_extension_keys_on_target_not_host() {
    // The Android cross-compile (bionic) emits an ELF `.so` even from a
    // macOS or Windows host.
    assert_eq!(native_lib_extension("linux-bionic-arm64"), "so");
    assert_eq!(native_lib_extension("linux-x64"), "so");
    assert_eq!(native_lib_extension("osx-arm64"), "dylib");
    // iOS publishes a static archive (NativeLib=Static), not a dylib.
    assert_eq!(native_lib_extension("ios-arm64"), "a");
    assert_eq!(native_lib_extension("win-x64"), "dll");
}

#[test]
fn native_lib_name_for_ios_is_static_archive() {
    let path = Path::new("GameAssembly.csproj");
    for rid in ["ios-arm64", "iossimulator-arm64"] {
        let names = native_lib_name_candidates(path, rid);
        assert!(
            names.iter().any(|i| i == "GameAssembly.a"),
            "expected GameAssembly.a for {rid}, got {names:?}"
        );
    }
    assert_eq!(native_lib_extension("iossimulator-arm64"), "a");
}

#[test]
fn builder_project_not_found() {
    let builder = NativeAotBuilder::new("/nonexistent/project.csproj", Path::new("workspace"), "");
    let result = builder.build();
    assert!(matches!(result.unwrap_err(), NativeAotError::ProjectNotFound(_)));
}

#[test]
fn builder_configuration() {
    let builder = NativeAotBuilder::new("test.csproj", Path::new("workspace"), "")
        .configuration("Debug")
        .runtime_identifier("osx-arm64")
        .output_dir("/tmp/out");
    assert_eq!(builder.configuration, "Debug");
    assert_eq!(builder.runtime_identifier, "osx-arm64");
}

#[test]
fn build_incremental_skips_when_not_stale() {
    let tmp = tempfile::tempdir().unwrap();
    let project_dir = tmp.path();

    let manifest = CSharpManifest::new(project_dir);
    manifest.save().unwrap();

    let expected_output = project_dir.join("out");
    let builder = NativeAotBuilder::new(project_dir, project_dir, "").output_dir(&expected_output);

    let result = builder.build_incremental().unwrap();
    assert_eq!(result, expected_output);
}

#[test]
fn canceled_incremental_build_does_not_report_a_cached_success() {
    let directory = tempfile::tempdir().unwrap();
    CSharpManifest::new(directory.path()).save().unwrap();
    let result = NativeAotBuilder::new(directory.path(), directory.path(), "")
        .control(DotnetSdkControl {
            deadline: Some(std::time::Instant::now()),
            cancellation: None,
        })
        .build_incremental();
    let Err(NativeAotError::DotnetSdk(DotnetSdkError::Process(error))) = result else {
        panic!("expired budget reported a cached success: {result:?}");
    };
    assert_eq!(error.kind, acacia_process_supervisor::ProcessRunErrorKind::Deadline);
}

#[cfg(unix)]
#[test]
fn source_generator_build_waits_for_the_plain_output_root() {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };
    let directory = tempfile::tempdir().unwrap();
    let generator = directory.path().join("SourceGenerator");
    std::fs::create_dir(&generator).unwrap();
    std::fs::write(generator.join("Acacia.SourceGenerator.csproj"), "<Project />").unwrap();
    let executable = directory.path().join("dotnet");
    acacia_process_supervisor::write_executable(&executable, "#!/bin/sh\ntouch started\nexit 0\n".as_bytes())
        .expect("write the executable");
    let sdk = DotnetSdk::from_install(
        directory.path().to_owned(),
        executable,
        "fixture".into(),
        "osx-arm64".into(),
        directory.path().to_owned(),
    );
    let root = directory.path().join("target/dotnet");
    let held = crate::lock_engine_output_root(&root, None, &|| false).unwrap();
    let canceled = Arc::new(AtomicBool::new(false));
    let control = DotnetSdkControl {
        deadline: Some(Instant::now() + Duration::from_secs(15)),
        cancellation: Some(Arc::clone(&canceled)),
    };
    let signal = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        canceled.store(true, Ordering::Release);
    });
    let result = ensure_source_generator_dll(directory.path(), &sdk, &control, &root);
    signal.join().unwrap();
    assert!(
        !generator.join("started").exists(),
        "the build ran while the root was held"
    );
    assert!(matches!(result, Err(NativeAotError::Output(_))), "{result:?}");
    drop(held);
}

#[cfg(unix)]
#[test]
fn source_generator_build_obeys_cancellation_after_it_starts() {
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::{Duration, Instant},
    };
    let directory = tempfile::tempdir().unwrap();
    let generator = directory.path().join("SourceGenerator");
    std::fs::create_dir(&generator).unwrap();
    std::fs::write(generator.join("Acacia.SourceGenerator.csproj"), "<Project />").unwrap();
    let executable = directory.path().join("dotnet");
    acacia_process_supervisor::write_executable(
        &executable,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > started\nexec sleep 30\n".as_bytes(),
    )
    .expect("write the executable");
    let sdk = DotnetSdk::from_install(
        directory.path().to_owned(),
        executable,
        "fixture".into(),
        "osx-arm64".into(),
        directory.path().to_owned(),
    );
    let canceled = Arc::new(AtomicBool::new(false));
    let control = DotnetSdkControl {
        deadline: Some(Instant::now() + Duration::from_secs(15)),
        cancellation: Some(Arc::clone(&canceled)),
    };
    let started = generator.join("started");
    let signal = std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(10);
        while !started.is_file() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        canceled.store(true, Ordering::Release);
        std::fs::read_to_string(started)
    });
    let result = ensure_source_generator_dll(
        directory.path(),
        &sdk,
        &control,
        &directory.path().join("target/dotnet"),
    );
    let arguments = signal.join().unwrap().expect("source generator command started");
    assert!(arguments.starts_with("build\n"), "{arguments}");
    assert!(arguments.contains("Acacia.SourceGenerator.csproj\n"));
    let Err(NativeAotError::Process(error)) = result else {
        panic!("{result:?}")
    };
    assert_eq!(error.kind, acacia_process_supervisor::ProcessRunErrorKind::Canceled);
    assert!(error.cleanup_complete, "{error}");
}

#[test]
fn nativeaot_path_prepends_preserve_the_private_command_path() {
    let private = PathBuf::from("private-dotnet-root");
    let ndk = PathBuf::from("android-ndk-bin");
    let mut command = Command::new("unused");
    command.env("PATH", std::env::join_paths([&private]).unwrap());

    prepend_env_path(&mut command, "PATH", std::slice::from_ref(&ndk));

    let configured = command
        .get_envs()
        .find(|(name, _)| *name == OsStr::new("PATH"))
        .and_then(|(_, value)| value)
        .expect("PATH remains explicitly configured");
    assert_eq!(std::env::split_paths(configured).collect::<Vec<_>>(), [ndk, private]);
}

#[cfg(unix)]
fn fixture_sdk(directory: &Path, script: &str) -> DotnetSdk {
    let executable = directory.join("dotnet");
    acacia_process_supervisor::write_executable(&executable, script.as_bytes()).expect("write the executable");
    DotnetSdk::from_install(
        directory.to_owned(),
        executable,
        "fixture".into(),
        "linux-x64".into(),
        directory.to_owned(),
    )
}

#[cfg(unix)]
#[test]
fn a_failed_publish_reports_its_exit_code_and_streams_not_a_missing_library() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("Game.csproj");
    std::fs::write(&project, "<Project />").unwrap();
    let sdk = fixture_sdk(
        directory.path(),
        "#!/bin/sh\necho published-out\necho publish-broke >&2\nexit 4\n",
    );
    let builder = NativeAotBuilder::new(&project, &directory.path().join("target"), "")
        .output_dir(directory.path().join("out"))
        .runtime_identifier("linux-x64");

    let Err(NativeAotError::PublishNonZeroExit { status, stdout, stderr }) = builder.publish(&sdk, &project) else {
        panic!("a failing publish was not reported as PublishNonZeroExit");
    };
    assert_eq!(status.code(), Some(4));
    assert!(stdout.contains("published-out"), "{stdout}");
    assert!(stderr.contains("publish-broke"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_failed_source_generator_build_reports_its_exit_code_and_streams() {
    let directory = tempfile::tempdir().unwrap();
    let generator = directory.path().join("SourceGenerator");
    std::fs::create_dir(&generator).unwrap();
    std::fs::write(generator.join("Acacia.SourceGenerator.csproj"), "<Project />").unwrap();
    let sdk = fixture_sdk(
        directory.path(),
        "#!/bin/sh\necho generator-out\necho generator-broke >&2\nexit 7\n",
    );

    let Err(NativeAotError::SourceGeneratorBuildNonZeroExit { status, stdout, stderr }) = ensure_source_generator_dll(
        directory.path(),
        &sdk,
        &DotnetSdkControl::default(),
        &directory.path().join("target/dotnet"),
    ) else {
        panic!("a failing source generator build was not reported as SourceGeneratorBuildNonZeroExit");
    };
    assert_eq!(status.code(), Some(7));
    assert!(stdout.contains("generator-out"), "{stdout}");
    assert!(stderr.contains("generator-broke"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_successful_publish_with_no_library_reports_the_missing_output() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("Game.csproj");
    std::fs::write(&project, "<Project />").unwrap();
    let sdk = fixture_sdk(directory.path(), "#!/bin/sh\nexit 0\n");
    let output = directory.path().join("out");
    let builder = NativeAotBuilder::new(&project, &directory.path().join("target"), "")
        .output_dir(&output)
        .runtime_identifier("linux-x64");

    let Err(NativeAotError::OutputNotFound(path)) = builder.publish(&sdk, &project) else {
        panic!("a publish that wrote no library was not reported as OutputNotFound");
    };
    assert_eq!(path, output.display().to_string());
}

#[cfg(unix)]
#[test]
fn publish_passes_non_empty_msbuild_properties_and_skips_empty_ones() {
    let directory = tempfile::tempdir().unwrap();
    let project = directory.path().join("Game.csproj");
    std::fs::write(&project, "<Project />").unwrap();
    let log = directory.path().join("args.log");
    let sdk = fixture_sdk(
        directory.path(),
        &format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > \"{}\"\nexit 0\n", log.display()),
    );
    let output = directory.path().join("out");
    std::fs::create_dir_all(&output).unwrap();
    std::fs::write(output.join("libGame.so"), b"").unwrap();

    let builder = NativeAotBuilder::new(&project, &directory.path().join("target"), "")
        .output_dir(&output)
        .runtime_identifier("linux-x64")
        .msbuild_property("StripSymbols", "true")
        .msbuild_property("BlankProperty", "")
        .msbuild_property("AcaciaExtra", "a;b");

    builder.publish(&sdk, &project).unwrap();

    let arguments: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(arguments.contains(&"-p:StripSymbols=true".to_string()), "{arguments:?}");
    assert!(arguments.contains(&"-p:AcaciaExtra=a%3Bb".to_string()), "{arguments:?}");
    assert!(
        !arguments.iter().any(|arg| arg.starts_with("-p:BlankProperty=")),
        "{arguments:?}"
    );
}
