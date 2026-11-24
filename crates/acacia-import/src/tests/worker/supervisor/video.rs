use super::*;
use acacia_asset::Importer;
use acacia_video_import::video_import_settings::video_import_settings_schema;

#[test]
fn cancellation_contains_each_blocked_video_stage_and_removes_partial_outputs() {
    blocked_stages(true);
}

#[test]
fn video_budget_contains_each_blocked_stage_without_using_the_pool_timeout() {
    blocked_stages(false);
}

fn blocked_stages(cancel: bool) {
    let project = tempfile::tempdir().unwrap();
    let initialization = WorkerInitialization::new(
        ENGINE_IDENTITY,
        ImportTarget::default(),
        vec!["acacia-core".into(), "acacia-video".into()],
        Vec::new(),
    )
    .unwrap();
    let registry = Arc::new(
        ImporterRegistry::start_worker_with_config(
            &fixture_worker_path(),
            &initialization,
            pool_config(1, Duration::from_secs(10), Duration::from_secs(30)),
            crate::ImportPreparationControl::default(),
        )
        .unwrap(),
    );
    for (stage, transcode) in [
        ("probing", false),
        ("profile", false),
        ("runtime compatibility", false),
        ("validation", false),
        ("copying", false),
        ("publishing", false),
        ("transcoding", true),
        ("transcoded validation", true),
        ("wrapping", true),
    ] {
        let source = project.path().join("clip.webm");
        std::fs::write(
            &source,
            include_bytes!("../../../../../acacia-video/src/decode/fixtures/stereo_audio.webm"),
        )
        .unwrap();
        std::fs::write(source.with_extension("block-stage"), stage).unwrap();
        let entered = source.with_extension("entered");
        let _ = std::fs::remove_file(&entered);
        let request = request(
            project.path(),
            &source,
            transcode,
            if cancel { 0.0 } else { 2.0 },
        );
        let output = PathBuf::from(request.output_path(request.asset_id()));
        std::fs::create_dir_all(output.parent().unwrap()).unwrap();
        std::fs::write(&output, b"previous successful artifact").unwrap();
        let pending = output.with_file_name(format!(".{}.video-import", request.asset_id()));
        let media = output.with_file_name(format!(".{}.video-transcode", request.asset_id()));
        let cancellation = ImportBatchCancellation::new();
        let worker_cancellation = cancellation.clone();
        let worker_registry = Arc::clone(&registry);
        let work = request.clone();
        let active = std::thread::spawn(move || {
            worker_registry.execute(
                "video",
                &work,
                &mut CancellationSink {
                    cancellation: worker_cancellation,
                },
            )
        });
        let pid = wait_for_pid(&entered);
        // Simulate native work which already created both partial files.
        std::fs::write(&pending, b"partial artifact").unwrap();
        std::fs::write(&media, b"partial encoded media").unwrap();
        let requested = Instant::now();
        if cancel {
            cancellation.cancel();
        }
        let failure = active.join().unwrap().expect_err(stage);
        assert_execution_failure(
            &failure,
            if cancel {
                ImportFailureKind::Canceled
            } else {
                ImportFailureKind::TimedOut
            },
            &request,
        );
        assert!(
            requested.elapsed() < Duration::from_secs(5),
            "{stage}: {failure}"
        );
        wait_for_process_exit(pid);
        assert!(!pending.exists(), "{stage}: partial artifact survived");
        assert!(!media.exists(), "{stage}: partial media survived");
        assert_eq!(
            std::fs::read(&output).unwrap(),
            b"previous successful artifact"
        );
        std::fs::remove_file(source.with_extension("block-stage")).unwrap();
    }
    let source = project.path().join("clip.webm");
    let request = request(project.path(), &source, false, 0.0);
    let result = registry
        .execute("video", &request, &mut ())
        .expect("replacement worker imports normally");
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].type_name, "acacia.video.videoclip");
    assert!(
        std::fs::metadata(&result.outputs[0].output_path)
            .unwrap()
            .len()
            > 0
    );
    registry.shutdown().unwrap();
}

fn request(project: &Path, source: &Path, transcode: bool, seconds: f64) -> ImportExecuteRequest {
    let mut settings = video_import_settings_schema().defaults().values().clone();
    settings.insert(
        "mode".into(),
        acacia_asset::ImporterSettingValue::String(
            if transcode { "transcode" } else { "preserve" }.into(),
        ),
    );
    settings.insert(
        "max_import_seconds".into(),
        acacia_asset::ImporterSettingValue::Float(seconds),
    );
    let settings = ImporterSettings::new(settings).unwrap();
    let metadata = acacia_video_import::VideoImporter.metadata();
    let primary = ImportPrimaryInput::new(
        AssetId::new(),
        AssetKey::project("clip.webm").unwrap(),
        hash_file(source).unwrap(),
    )
    .unwrap();
    let importer = ImporterActionIdentity::new(
        "video",
        metadata.algorithm_version.clone(),
        metadata.algorithm_version,
        "acacia-video",
        ENGINE_IDENTITY,
        ImporterImplementation::BuiltIn,
    )
    .unwrap();
    let identity = ImportActionIdentity::new(
        primary,
        Vec::new(),
        Vec::new(),
        settings,
        ImportTarget::default(),
        importer,
    )
    .unwrap();
    ImportExecuteRequest::new(
        identity,
        source.to_string_lossy(),
        project.join("objects").to_string_lossy(),
        project.to_string_lossy(),
    )
    .unwrap()
}
