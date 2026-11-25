use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportExecuteRequest, ImportPrimaryInput, ImportProgressSink,
    ImportTarget, Importer, ImporterActionIdentity, ImporterImplementation, ImporterSettings,
    hash_file,
};
use acacia_core::AssetId;
use acacia_import::{
    ImportBatchCancellation, ImportFailure, ImportFailureContext, ImportFailureKind,
    ImportFailurePhase, WorkerPoolConfig, start_importer_registry_fixture_with_config,
};
use acacia_import_protocol::WorkerInitialization;
use acacia_video_import::video_import_settings::video_import_settings_schema;

const ENGINE_IDENTITY: &str = "acacia-test-engine";

struct CancellationSink {
    cancellation: ImportBatchCancellation,
}

impl ImportProgressSink for CancellationSink {
    fn report(&mut self, _update: acacia_asset::ImportProgressUpdate) {}

    fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }
}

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
        start_importer_registry_fixture_with_config(
            &crate::import_support::fixture_worker_path(),
            &initialization,
            pool_config(1, Duration::from_secs(10), Duration::from_secs(30)),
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
            include_bytes!("../../../acacia-video/src/decode/fixtures/stereo_audio.webm"),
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
}

fn pool_config(
    max_workers: usize,
    acquire_timeout: Duration,
    request_timeout: Duration,
) -> WorkerPoolConfig {
    WorkerPoolConfig::new(
        NonZeroUsize::new(max_workers).unwrap(),
        Duration::from_secs(5),
        acquire_timeout,
        request_timeout,
        Duration::from_secs(1),
    )
    .unwrap()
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

fn wait_for_file(path: &Path) {
    let started = Instant::now();
    while !path.is_file() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "timed out waiting for `{}`",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn wait_for_pid(path: &Path) -> u32 {
    wait_for_file(path);
    std::fs::read_to_string(path).unwrap().parse().unwrap()
}

fn assert_execution_failure(
    failure: &ImportFailure,
    kind: ImportFailureKind,
    request: &ImportExecuteRequest,
) {
    assert_eq!(failure.phase(), ImportFailurePhase::Execution);
    assert_eq!(failure.kind(), kind);
    assert_eq!(failure.target(), request.target());
    match failure.context() {
        ImportFailureContext::Action {
            source_path,
            action,
        } => {
            assert_eq!(source_path, request.source_path());
            assert_eq!(action.as_ref(), request.identity());
        }
        context => panic!("expected action failure context, received {context:?}"),
    }
}

fn wait_for_process_exit(pid: u32) {
    let pid = i32::try_from(pid).unwrap();
    let started = Instant::now();
    loop {
        // SAFETY: Signal `0` sends nothing and only reports whether the worker `pid` still exists.
        let result = unsafe { libc::kill(pid, 0) };
        if result == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "process {pid} survived containment termination"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
