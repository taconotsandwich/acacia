use std::{env, fs, path::Path, process::Command};

use acacia_test::{TestFailure, TestHost, TestLanguage};
use acacia_test_runner::{
    TestBuildRequest, TestImage, TestRunReport, TestRunRequest, TestRunner, TestRuntime, TestTarget,
};

use acacia_test_runner::stage_fresh_import_worker;

#[test]
#[ignore = "builds the production audio host and runs it against an isolated Linux audio server"]
fn native_virtual_backend_lifecycle() {
    qualify(
        TestHost::App,
        TestRuntime::Default,
        false,
        "native_virtual_backend_lifecycle",
    );
}

#[test]
#[ignore = "runs native and managed lifecycle cases against an isolated Linux audio server"]
fn managed_virtual_backend_lifecycle() {
    qualify(
        TestHost::App,
        TestRuntime::Default,
        true,
        "managed_virtual_backend_lifecycle",
    );
}

#[test]
#[ignore = "runs native and managed lifecycle cases in the packed CoreCLR Player"]
fn packaged_coreclr_virtual_backend_lifecycle() {
    qualify(
        TestHost::Player,
        TestRuntime::Coreclr,
        true,
        "packaged_coreclr_virtual_backend_lifecycle",
    );
}

#[test]
#[ignore = "runs native and managed lifecycle cases in the packed NativeAOT Player"]
fn packaged_nativeaot_virtual_backend_lifecycle() {
    qualify(
        TestHost::Player,
        TestRuntime::Nativeaot,
        true,
        "packaged_nativeaot_virtual_backend_lifecycle",
    );
}

fn qualify(host: TestHost, runtime: TestRuntime, managed: bool, name: &str) {
    let backend = env::var("ACACIA_AUDIO_LIVE_BACKEND")
        .expect("select jack, pipewire, or pulseaudio for the private acceptance server");
    let backends: Vec<_> = backend.split(',').collect();
    assert!(
        backends
            .iter()
            .all(|backend| matches!(*backend, "jack" | "pipewire" | "pulseaudio"))
    );
    let directory = super::project_support::QualificationDirectory::new(
        "ACACIA_AUDIO_LIVE_TEST_PROJECT",
        "audio-acceptance",
    );
    if env::var_os("ACACIA_AUDIO_TEST_CONTROL").is_none() {
        write_project(&directory.project, managed);
        // Compile before starting the private server. Its 90-second runtime
        // budget then covers execution and cleanup, not a cold production build.
        let app = acacia_test_runner::project_image(
            &directory.project,
            TestBuildRequest {
                timeout: super::project_support::build_timeout(),
                ..Default::default()
            },
            &Default::default(),
            &Default::default(),
        )
        .expect("build the production audio host");
        let prepared = app.clone();
        let discovered = TestRunner::with_builder(move |_, _, _| Ok(prepared.clone()))
            .discover(&directory.project, Default::default())
            .expect("prepare the production audio host");
        assert_eq!(
            discovered
                .iter()
                .filter(|case| case.options.tags.iter().any(|tag| tag == "live"))
                .count(),
            if managed { 2 } else { 1 }
        );
        let player = if host == TestHost::Player {
            stage_fresh_import_worker(&directory.project);
            Some(
                acacia_test_runner::project_image(
                    &directory.project,
                    TestBuildRequest {
                        host,
                        runtime,
                        timeout: super::project_support::build_timeout(),
                        ..Default::default()
                    },
                    &Default::default(),
                    &Default::default(),
                )
                .expect("prepare packed audio acceptance before starting the server"),
            )
        } else {
            None
        };
        fs::write(
            directory.project.join("caches/live-audio-images.json"),
            serde_json::to_vec(&serde_json::json!({
                "app": app, "player": player, "runtime": runtime.as_str(),
                "host": if host == TestHost::Player { "player" } else { "app" },
            }))
            .unwrap(),
        )
        .unwrap();
        for backend in backends {
            run_fixture(&directory.project, backend, name);
        }
        return;
    }
    assert_eq!(backends.len(), 1, "each private server runs one backend");
    let mut request = TestRunRequest::new(&directory.project);
    request.host = Some(host);
    request.runtime = runtime;
    request.tags = vec!["audio".into(), "live".into()];
    let report = prepared_runner(&directory.project, host, runtime)
        .run(&request, |_| {})
        .expect("execute audio lifecycle");
    check_report(&report, &backend, managed, host);
}

fn prepared_runner(project: &Path, host: TestHost, runtime: TestRuntime) -> TestRunner {
    let images: serde_json::Value =
        serde_json::from_slice(&fs::read(project.join("caches/live-audio-images.json")).unwrap())
            .unwrap();
    assert_eq!(images["runtime"], runtime.as_str());
    assert_eq!(
        images["host"],
        if host == TestHost::Player {
            "player"
        } else {
            "app"
        }
    );
    let app: TestImage = serde_json::from_value(images["app"].clone()).unwrap();
    let player: Option<TestImage> = serde_json::from_value(images["player"].clone()).unwrap();
    // Execute the exact production images built above. Server lifetime covers
    // runtime checks only, including when packaging regenerates Cargo inputs.
    TestRunner::with_builder(move |_, request, canceled| {
        if canceled.load(std::sync::atomic::Ordering::Acquire) {
            return Err(TestFailure::new(
                acacia_test::FailureKind::Canceled,
                "audio acceptance canceled",
            ));
        }
        if request.target != TestTarget::Native {
            return Err(TestFailure::assertion(
                "private audio servers require a native host",
            ));
        }
        match (request.host, request.runtime) {
            (TestHost::App, TestRuntime::Default) => Ok(app.clone()),
            (TestHost::Player, selected) if selected == runtime => player
                .clone()
                .ok_or_else(|| TestFailure::assertion("missing prepared Player")),
            _ => Err(TestFailure::assertion(
                "audio acceptance requested an unprepared host",
            )),
        }
    })
}

fn check_report(report: &TestRunReport, backend: &str, managed: bool, host: TestHost) {
    let languages = if managed {
        vec![TestLanguage::Rust, TestLanguage::Csharp]
    } else {
        vec![TestLanguage::Rust]
    };
    assert_eq!(report.results.len(), languages.len(), "{report:#?}");
    for language in &languages {
        assert_eq!(
            report
                .results
                .iter()
                .filter(|result| result.descriptor.language == *language)
                .count(),
            1
        );
    }
    for result in &report.results {
        assert!(result.passed(), "{result:#?}");
        assert!(languages.contains(&result.descriptor.language));
        assert_eq!(result.descriptor.options.host, host);
        let observations = |name: &str| {
            result
                .observations
                .iter()
                .filter(move |item| item.name == name)
                .map(|item| &item.value)
                .collect::<Vec<_>>()
        };
        let environments = observations("environment");
        assert_eq!(environments.len(), 3, "{result:#?}");
        for environment in environments {
            assert_eq!(environment["backend"], backend);
            assert_eq!(environment["hardware_coverage"], "untested");
            assert_eq!(environment["effective"]["mode"], "realtime");
        }
        let signals = observations("signal");
        assert_eq!(signals.len(), 3);
        for signal in signals {
            assert!(signal["matching_frames"].as_u64().unwrap() >= 512);
            assert!(
                signal["capture_to_dsp_drift_frames"]
                    .as_f64()
                    .unwrap()
                    .is_finite()
            );
        }
        let recordings = observations("recording");
        assert_eq!(recordings.len(), 1);
        assert_eq!(recordings[0]["dropped_frames"], 0);
        assert_eq!(recordings[0]["finished"], true);
        let switches = observations("switch");
        assert_eq!(switches.len(), 1);
        assert_eq!(switches[0]["manual_frames"], 512);
        assert_eq!(switches[0]["input_suspended"], true);
        let cleanup = observations("cleanup");
        assert_eq!(cleanup.len(), 1);
        assert_eq!(cleanup[0]["device_open"], false);
        assert_eq!(cleanup[0]["capture_closed"], true);
        assert_eq!(cleanup[0]["voice_released"], true);
        assert_eq!(observations("notices").len(), 1);
        if result.descriptor.language == TestLanguage::Csharp {
            assert_eq!(switches[0]["recorded_clip_signal_verified"], true);
            assert!(switches[0]["take_matching_frames"].as_u64().unwrap() >= 512);
            let cleanup = observations("managed_cleanup");
            assert_eq!(cleanup.len(), 1);
            assert_eq!(cleanup[0]["handles_released"], true);
            assert_eq!(cleanup[0]["subscriptions_released"], true);
        }
    }
    assert!(report.artifact_root.join("results.json").is_file());
    println!(
        "Live audio acceptance report: {}",
        report.artifact_root.display()
    );
}

fn write_project(project: &Path, managed: bool) {
    super::write_project(project);
    if managed {
        super::managed::add_to_project(project);
        for (name, source) in [
            ("LiveFixture.cs", include_str!("LiveFixture.cs")),
            ("ManagedLiveAudio.cs", include_str!("ManagedLiveAudio.cs")),
        ] {
            fs::write(
                project.join("assets/scripts/csharp/Tests").join(name),
                source,
            )
            .unwrap();
        }
    }
    let manifest_path = project.join("acacia.toml");
    let mut manifest = fs::read_to_string(&manifest_path).unwrap();
    manifest.push_str(
        "\n[build.features]\naudio_jack = true\naudio_pipewire = true\naudio_pulseaudio = true\n",
    );
    fs::write(manifest_path, manifest).unwrap();
    for (name, source) in [
        ("live.rs", include_str!("live.rs.in")),
        ("live_support.rs", include_str!("live_support.rs.in")),
    ] {
        fs::write(project.join("scripts/src").join(name), source).unwrap();
    }
    let source_path = project.join("scripts/src/lib.rs");
    let mut source = fs::read_to_string(&source_path).unwrap();
    source.push_str("\n#[cfg(all(feature = \"acacia-tests\", unix))]\nmod live;\n#[cfg(all(feature = \"acacia-tests\", unix))]\nmod live_support;\n");
    fs::write(source_path, source).unwrap();
}

fn run_fixture(project: &Path, backend: &str, name: &str) {
    // Unix socket paths must stay short even when build temporaries live in a
    // deeply nested worktree. The prepared project stays in its build directory.
    let temporary = tempfile::Builder::new()
        .prefix("acacia-audio-live-")
        .tempdir_in("/tmp")
        .expect("create private audio server directory");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join(format!(
        "crates/acacia-audio/tests/fixtures/{backend}/run.py"
    ));
    let mut command = Command::new("uv");
    command.args(["run", "--no-project", "--python", "python3", "python"]);
    command
        .arg(script)
        .arg("--binary")
        .arg(env::current_exe().unwrap());
    command.arg("--filter").arg(format!("live::{name}"));
    let (output, input) = match backend {
        "jack" => {
            command.arg("--jackd").arg(
                env::var_os("ACACIA_AUDIO_JACKD")
                    .expect("ACACIA_AUDIO_JACKD must point to the private fixture's JACK server"),
            );
            ("jack:output", "jack:input")
        }
        "pipewire" => {
            command.arg("--binaries").arg(
                env::var_os("ACACIA_AUDIO_PIPEWIRE_BIN").expect(
                    "ACACIA_AUDIO_PIPEWIRE_BIN must point to the fixture's PipeWire binaries",
                ),
            );
            ("pipewire:output_default", "pipewire:sink_default")
        }
        "pulseaudio" => {
            command
                .arg("--sysroot")
                .arg(env::var_os("ACACIA_AUDIO_PULSE_SYSROOT").expect(
                "ACACIA_AUDIO_PULSE_SYSROOT must point to the fixture's PulseAudio installation",
            ));
            ("pulseaudio:acacia_sink", "pulseaudio:acacia_sink.monitor")
        }
        _ => unreachable!(),
    };
    let status = command
        .env("TMPDIR", temporary.path())
        .env("ACACIA_AUDIO_LIVE_TEST_PROJECT", project)
        .env("ACACIA_AUDIO_LIVE_BACKEND", backend)
        .env("ACACIA_AUDIO_LIVE_OUTPUT", output)
        .env("ACACIA_AUDIO_LIVE_INPUT", input)
        .status()
        .expect("launch the private audio fixture");
    assert!(
        status.success(),
        "{backend} production-host acceptance failed: {status}"
    );
}
