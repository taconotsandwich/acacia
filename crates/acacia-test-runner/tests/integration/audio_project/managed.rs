use std::{fs, path::Path};

use acacia_test::{TestHost, TestLanguage};
use acacia_test_runner::{TestRunRequest, TestRuntime};

use crate::support::import_worker;

#[path = "bank_assets.rs"]
mod bank_assets;

#[path = "managed_abi.rs"]
mod managed_abi;

#[test]
#[ignore = "compiles C# and runs both audio APIs in the production script host"]
fn managed_offline_audio_matches_native_signals_clocks_recordings_and_cleanup() {
    qualify(
        TestHost::App,
        TestRuntime::Default,
        "ACACIA_AUDIO_MANAGED_TEST_PROJECT",
    );
}

#[test]
#[ignore = "builds and executes the packed CoreCLR audio acceptance application"]
fn packaged_coreclr_audio_preserves_native_and_managed_behavior() {
    qualify(
        TestHost::Player,
        TestRuntime::Coreclr,
        "ACACIA_AUDIO_CORECLR_TEST_PROJECT",
    );
}

#[test]
#[ignore = "builds and executes the packed NativeAOT audio acceptance application"]
fn packaged_nativeaot_audio_preserves_native_and_managed_behavior() {
    qualify(
        TestHost::Player,
        TestRuntime::Nativeaot,
        "ACACIA_AUDIO_AOT_TEST_PROJECT",
    );
}

#[test]
#[ignore = "compiles C# and renders the real timeline binder in the production script host"]
fn managed_timeline_audio_renders_through_the_real_binder() {
    let directory = super::project_support::QualificationDirectory::new(
        "ACACIA_AUDIO_TIMELINE_TEST_PROJECT",
        "audio-acceptance",
    );
    let project = &directory.project;
    super::write_project(project);
    add_to_project(project);
    add_timeline_to_project(project);
    acacia_gpu_test_support::play_project_on_linked_gpu(project);
    let runner = super::project_support::runner();
    let discovered = runner
        .discover(project, Default::default())
        .expect("discover the timeline case beside the audio acceptance cases");
    assert_eq!(discovered.len(), 5, "{discovered:#?}");
    import_worker::stage_fresh_import_worker(project);
    import_assets(project);
    let mut request = TestRunRequest::new(project);
    request.host = Some(TestHost::App);
    request.runtime = TestRuntime::Default;
    request.tags = vec!["audio".into(), "timeline".into()];
    let report = runner
        .run(&request, |_| {})
        .expect("run the timeline audio case");
    assert_eq!(report.results.len(), 1, "{report:#?}");
    let result = &report.results[0];
    assert_eq!(result.descriptor.language, TestLanguage::Csharp);
    assert!(result.passed(), "{result:#?}");
    let scenarios = &result
        .observations
        .iter()
        .find(|item| item.name == "timeline_audio")
        .expect("the timeline case reports its rendered scenarios")
        .value;
    println!("Timeline audio scenarios: {scenarios}");
}

fn qualify(host: TestHost, runtime: TestRuntime, environment: &str) {
    let directory =
        super::project_support::QualificationDirectory::new(environment, "audio-acceptance");
    let project = &directory.project;
    super::write_project(project);
    add_to_project(project);
    acacia_gpu_test_support::play_project_on_linked_gpu(project);
    let runner = super::project_support::runner();
    let discovered = runner
        .discover(project, Default::default())
        .expect("discover audio acceptance cases before importing");
    assert_eq!(discovered.len(), 4, "{discovered:#?}");
    import_worker::stage_fresh_import_worker(project);
    if host == TestHost::App {
        import_assets(project);
    }
    let mut request = TestRunRequest::new(project);
    request.host = Some(host);
    request.runtime = runtime;
    request.tags = vec!["audio".into(), "offline".into()];
    let report = runner
        .run(&request, |_| {})
        .expect("run native and managed audio acceptance");
    super::check_report(&report, &[TestLanguage::Rust, TestLanguage::Csharp]);
    for result in &report.results {
        assert_eq!(result.descriptor.options.host, host);
        if result.descriptor.language == TestLanguage::Csharp
            && result.descriptor.name == "OfflineRecording"
        {
            let live = &result
                .observations
                .iter()
                .find(|item| item.name == "live_graph_updates")
                .expect("managed graph edits execute through the production runtime")
                .value;
            for field in [
                "definition_rendered",
                "scheduled_sample",
                "stale_graph_rejected",
                "fresh_controls_rendered",
                "detached_state_preserved",
            ] {
                assert_eq!(live[field], true, "{field}: {live}");
            }
            let multiband = &result
                .observations
                .iter()
                .find(|item| item.name == "multiband_lookahead")
                .expect("multiband lookahead renders through managed effect controls")
                .value;
            assert_eq!(multiband["latency_frames"], 240);
            assert_eq!(multiband["voice_and_bus_match_delayed_program"], true);
            let banks = &result
                .observations
                .iter()
                .find(|item| item.name == "bank_assets")
                .expect("managed bank assets execute through the production runtime")
                .value;
            assert_eq!(banks["asset_count"], 4);
            for field in [
                "original_identities",
                "wrong_type_rejected",
                "automatic_retention",
                "new_start_rejected",
                "event_rendered_after_unload",
                "final_release_unloaded",
                "graph_rendered_after_unload",
                "snapshot_preserved",
            ] {
                assert_eq!(banks[field], true, "{field}: {banks}");
            }
            let cost = &result
                .observations
                .iter()
                .find(|item| item.name == "stream_profile")
                .expect("managed file and memory streams report native I/O measurements")
                .value;
            assert!(cost["file_calls"].as_u64().unwrap() > 0);
            assert!(cost["file_bytes"].as_u64().unwrap() > 0);
            assert_eq!(cost["memory_calls"], 0);
            assert_eq!(cost["memory_bytes"], 0);
            assert_eq!(cost["cost_resets_verified"], true);
            assert_eq!(cost["live_buffer_changes_verified"], true);
            assert_eq!(cost["budget_rejection_preserves_policy"], true);
            assert_eq!(cost["refill_percent"], 73);
            assert_eq!(cost["prebuffer_percent"], 51);
            assert_eq!(cost["read_chunk_bytes"], 512);
            let processors = &result
                .observations
                .iter()
                .find(|item| item.name == "managed_processors")
                .expect("managed registrations render and reclaim in the actual application")
                .value;
            assert_eq!(processors["cycles"], 8);
            assert_eq!(processors["dsp_instances"], 16);
            assert_eq!(processors["spatializer_instances"], 64);
            assert_eq!(processors["spatializer_instances_per_voice"], 8);
            assert_eq!(processors["disposed_instances"], 80);
            assert_eq!(processors["callback_allocated_bytes"], 0);
            assert_eq!(processors["disposed_while_processing"], 0);
            assert_eq!(processors["reclamation_mode"], "manual");
            for field in [
                "factory_roots_released",
                "instance_roots_released",
                "failed_registration_releases_factory",
                "typed_parameters_verified",
                "typed_presets_verified",
                "typed_graph_verified",
                "bypass_verified",
                "unregister_preserves_instances",
                "callback_exception_contained",
            ] {
                assert_eq!(processors[field], true, "{field}: {processors}");
            }
            assert_eq!(processors["snapshot_overrides_verified"], true);
            let presets = &result
                .observations
                .iter()
                .find(|item| item.name == "managed_presets")
                .expect("managed preset loading renders through the production runtime")
                .value;
            for field in [
                "failure_preserves_audio",
                "failure_preserves_handle",
                "loading_preserves_audio",
                "complete_chain_rendered",
                "retired_handle_rejected",
                "initial_silence",
                "initial_position_preserved",
                "initial_chain_rendered",
                "bus_failure_preserves_audio_and_handle",
                "bus_loading_preserves_audio",
                "bus_complete_chain_rendered",
            ] {
                assert_eq!(presets[field], true, "{field}: {presets}");
            }
            let attenuation = &result
                .observations
                .iter()
                .find(|item| item.name == "custom_attenuation")
                .expect("custom attenuation renders in both spatial dimensions")
                .value;
            for field in [
                "two_dimensional_gain",
                "three_dimensional_gain",
                "caller_buffer_released",
                "source_curve_roundtrip",
                "source_inherited_gain",
            ] {
                assert_eq!(attenuation[field], true, "{field}: {attenuation}");
            }
            assert_eq!(attenuation["interpolated_gain"], 0.625);
            let pressure = &result
                .observations
                .iter()
                .find(|item| item.name == "managed_processor_gc_pressure")
                .expect("managed real-time limitations are measured under GC pressure")
                .value;
            assert!(pressure["allocated_bytes"].as_u64().unwrap() > 0);
            assert!(pressure["forced_collections"].as_u64().unwrap() > 0);
            assert_eq!(pressure["blocks"], 1024);
            assert_eq!(pressure["realtime_guarantee"], false);
            let resize = &result
                .observations
                .iter()
                .find(|item| item.name == "pcm_buffer_resize")
                .expect("managed PCM resizing preserves signal and stream identity")
                .value;
            assert_eq!(resize["frames"], 104);
            assert_eq!(resize["final_capacity"], 16);
            assert_eq!(resize["underrun_frames"], 0);
            for field in [
                "pending_resize_backpressure",
                "shrink_backpressure",
                "generation_preserved",
                "samples_preserved",
            ] {
                assert_eq!(resize[field], true, "{field}: {resize}");
            }
        }
    }
    if host == TestHost::Player {
        let target = acacia_build::TargetPlatform::detect_host();
        let built = project
            .join("builds/tests")
            .join(target.as_str())
            .join("release");
        assert!(built.join("data/runtime.bin").is_file());
        assert!(built.join("data/catalog.bin").is_file());
    }
}

fn import_assets(project: &Path) {
    let imports = acacia_import::ProjectImportService::open(
        project,
        acacia_import::HostPluginRole::Client,
        &acacia_asset::ImportTarget::editor(),
    )
    .expect("open production import service for the App host");
    let result = imports.import_all();
    let shutdown = imports.shutdown();
    shutdown.expect("stop acceptance import workers");
    result.expect("import audio assets before entering the App host");
}

// Kept out of add_to_project: this C# only compiles with acacia-timeline enabled, and the
// shared acceptance project must keep proving audio without it.
fn add_timeline_to_project(project: &Path) {
    let manifest = project.join("acacia.toml");
    let source = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        source.replace(
            "\"acacia-script-cs\"",
            "\"acacia-script-cs\", \"acacia-timeline\"",
        ),
    )
    .unwrap();
    // Four seconds at 48 kHz. ManagedTimelineAudio.cs reads the position back from the ramp.
    let frames = 192_000_u32;
    write_mono_wave(
        &project.join("assets/audio/timeline_ramp.wav"),
        (0..frames).map(|frame| 0.05 + 0.1 * f64::from(frame) / 48_000.0),
    );
    write_mono_wave(
        &project.join("assets/audio/timeline_level.wav"),
        (0..frames).map(|_| 0.1),
    );
    fs::write(
        project.join("assets/worlds/timeline_audio.acacia"),
        include_str!("timeline_audio.acacia"),
    )
    .unwrap();
    fs::write(
        project.join("assets/scripts/csharp/Tests/ManagedTimelineAudio.cs"),
        include_str!("ManagedTimelineAudio.cs"),
    )
    .unwrap();
}

fn write_mono_wave(path: &Path, samples: impl ExactSizeIterator<Item = f64>) {
    let data_bytes = u32::try_from(samples.len() * 2).unwrap();
    let mut wave = Vec::with_capacity(44 + samples.len() * 2);
    wave.extend_from_slice(b"RIFF");
    wave.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wave.extend_from_slice(b"WAVEfmt ");
    wave.extend_from_slice(&16_u32.to_le_bytes());
    wave.extend_from_slice(&1_u16.to_le_bytes());
    wave.extend_from_slice(&1_u16.to_le_bytes());
    wave.extend_from_slice(&48_000_u32.to_le_bytes());
    wave.extend_from_slice(&96_000_u32.to_le_bytes());
    wave.extend_from_slice(&2_u16.to_le_bytes());
    wave.extend_from_slice(&16_u16.to_le_bytes());
    wave.extend_from_slice(b"data");
    wave.extend_from_slice(&data_bytes.to_le_bytes());
    for sample in samples {
        wave.extend_from_slice(&((sample * 32_768.0).round() as i16).to_le_bytes());
    }
    fs::write(path, wave).unwrap();
}

pub(super) fn add_to_project(project: &Path) {
    fs::create_dir_all(project.join("assets/audio")).unwrap();
    bank_assets::add_to_project(project);
    fs::write(
        project.join("assets/audio/managed_processor.acaciadata"),
        include_str!("managed_processor.acaciadata"),
    )
    .unwrap();
    let manifest = project.join("acacia.toml");
    let source = fs::read_to_string(&manifest).unwrap();
    // Spatializer and attenuation probes exercise both placement APIs. Packaged
    // players derive their dimension features from this project's packages.
    let mut source = source.replace(
        "\"acacia-script-rs\"",
        "\"acacia-script-rs\", \"acacia-script-cs\", \"acacia-rendering2d\", \"acacia-rendering3d\"",
    );
    source.push_str("\n[scripting]\nentry_assembly = \"AudioAcceptance\"\n");
    fs::write(manifest, source).unwrap();
    for (name, source) in [
        (
            "AudioAcceptance.csproj",
            include_str!("AudioAcceptance.csproj"),
        ),
        (
            "Tests/ManagedOfflineAudio.cs",
            include_str!("ManagedOfflineAudio.cs"),
        ),
        ("Tests/WaveSamples.cs", include_str!("WaveSamples.cs")),
        (
            "Tests/ManagedTimePitch.cs",
            include_str!("ManagedTimePitch.cs"),
        ),
        ("Tests/ManagedPresets.cs", include_str!("ManagedPresets.cs")),
        (
            "Tests/ManagedMultiband.cs",
            include_str!("ManagedMultiband.cs"),
        ),
        (
            "Tests/ManagedLiveUpdates.cs",
            include_str!("ManagedLiveUpdates.cs"),
        ),
        ("Tests/StreamProfile.cs", include_str!("StreamProfile.cs")),
        (
            "Tests/ManagedPcmBuffer.cs",
            include_str!("ManagedPcmBuffer.cs"),
        ),
        (
            "Tests/ManagedBankAssets.cs",
            include_str!("ManagedBankAssets.cs"),
        ),
        (
            "Tests/ManagedAudioMemory.cs",
            include_str!("ManagedAudioMemory.cs"),
        ),
        (
            "Tests/ManagedRecordingMemory.cs",
            include_str!("ManagedRecordingMemory.cs"),
        ),
        (
            "Tests/ManagedCaptureMemory.cs",
            include_str!("ManagedCaptureMemory.cs"),
        ),
        (
            "Tests/ManagedProcessors.cs",
            include_str!("ManagedProcessors.cs"),
        ),
        (
            "Tests/ProcessorCallbacks.cs",
            include_str!("ProcessorCallbacks.cs"),
        ),
    ] {
        let path = project.join("assets/scripts/csharp").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    fs::write(
        project.join("global.json"),
        acacia_scripting_build::pinned_global_json(),
    )
    .unwrap();
}
