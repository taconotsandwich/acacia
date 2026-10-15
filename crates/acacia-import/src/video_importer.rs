use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportProgressSink, ImportProgressUpdate,
    ImportResult, ImportStage, Importer, ImporterMetadata,
};
use acacia_video::{BackendRegistry, DecodeBackend, DecodeInterrupt, DecodeRequest, Unsupported};
use acacia_video_ffmpeg::{SourceInspection, SourceVideoProfile, TranscodeOptions};

use crate::video_import_settings::{
    VideoImportMode, VideoValidation, decode_video_settings, video_import_settings_schema,
};

mod runtime_profile;

const _: () = assert!(
    acacia_video_ffmpeg::PROFILE_VERSION == 1,
    "raise the importer's algorithm version when the transcode profile changes",
);

/// Validates author video and publishes bytes in the profile a project asks
/// for, transcoding into the engine's own profile by default.
pub struct VideoImporter;

impl Importer for VideoImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "video",
            // The importer version, then each contract its output answers to:
            // the transcode profile (auto also transcodes AV1 outside the
            // engine's 8-bit 4:2:0 layout), the settings contract, and the
            // transcoded artifact contract.
            "v1-profile-1-settings-1-artifact-1",
            "acacia-video",
            acacia_video::IMPORTABLE_VIDEO_EXTENSIONS,
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        video_import_settings_schema()
    }

    fn analyze(
        &self,
        request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        // Refused here as well as in `execute` so a project learns its
        // settings are wrong while the editor is looking at the asset, rather
        // than when the import runs.
        decode_video_settings(request.settings())?;
        Ok(acacia_asset::ImportAnalysis::new(
            self.metadata().algorithm_version,
        )?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        progress: &mut dyn ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        self.execute_with_registry(ctx, progress, default_backend_registry)
    }
}

impl VideoImporter {
    fn execute_with_registry<'registry>(
        &self,
        ctx: &ImportExecuteRequest,
        progress: &mut dyn ImportProgressSink,
        registry: impl Fn() -> Result<&'registry BackendRegistry, AssetRegistryError>,
    ) -> Result<ImportResult, AssetRegistryError> {
        let output_path = PathBuf::from(ctx.output_path(ctx.asset_id()));
        let pending_output = PendingVideoOutput::new(output_path, ctx.asset_id())?;
        let source_path = Path::new(ctx.source_path());

        let settings = decode_video_settings(ctx.settings())?;
        let deadline = import_deadline(settings.max_import_seconds)?;

        ensure_not_cancelled(progress)?;
        progress.report(progress_update("probing", 0, None));
        // Three questions in the order that costs least. What does the header
        // claim? Is the claim within the source limits? Does the requested
        // mode preserve that claim or send it through the transcoder? Only the
        // preserve path has another question before an output can be written.
        let inspection = acacia_video_ffmpeg::inspect_path(source_path).map_err(|error| {
            AssetRegistryError::Import(format!("video could not be read: {error}"))
        })?;
        ensure_not_cancelled(progress)?;
        settings
            .limits()
            .check(&inspection)
            .map_err(|error| AssetRegistryError::Import(format!("video refused: {error}")))?;
        let profile_affects_decision = match settings.mode {
            VideoImportMode::Auto => true,
            VideoImportMode::Preserve => settings.reject_unsupported_profile,
            VideoImportMode::Transcode => false,
        };
        let source_profile = if inspection.codec == acacia_video::VideoCodec::Av1
            && profile_affects_decision
        {
            ensure_not_cancelled(progress)?;
            Some(
                acacia_video_ffmpeg::inspect_video_profile_path(source_path).map_err(|error| {
                    AssetRegistryError::Import(format!(
                        "video profile could not be read for '{}': {error}",
                        source_path.display()
                    ))
                })?,
            )
        } else {
            None
        };
        let transcode_options = settings.transcode_options(deadline);
        let mut transcode = should_transcode(
            settings.mode,
            &inspection,
            source_profile.as_ref(),
            &transcode_options,
        );

        if !transcode && profile_affects_decision {
            if settings.mode == VideoImportMode::Preserve {
                refuse_noncanonical_pixel_format(source_profile.as_ref())?;
                refuse_unplayable_profile(&inspection, registry()?.terminal())?;
            }
            match runtime_profile::validate(source_path, false, deadline, progress) {
                Ok(()) => {}
                Err(acacia_video::VideoError::Unsupported(_))
                    if settings.mode == VideoImportMode::Auto =>
                {
                    transcode = true
                }
                Err(error) => {
                    return Err(video_work_error(
                        error,
                        "runtime compatibility",
                        source_path,
                        settings.max_import_seconds,
                        deadline,
                    ));
                }
            }
        }

        if !transcode {
            if settings.reject_unsupported_profile {
                refuse_noncanonical_pixel_format(source_profile.as_ref())?;
                refuse_unplayable_profile(&inspection, registry()?.terminal())?;
            }

            if settings.validation == VideoValidation::Full {
                ensure_not_cancelled(progress)?;
                if settings.reject_unsupported_profile {
                    runtime_profile::validate(source_path, true, deadline, progress).map_err(
                        |error| {
                            video_work_error(
                                error,
                                "runtime validation",
                                source_path,
                                settings.max_import_seconds,
                                deadline,
                            )
                        },
                    )?;
                }
                acacia_video_ffmpeg::validate_path_with_deadline(source_path, deadline).map_err(
                    |error| {
                        video_work_error(
                            error,
                            "validation",
                            source_path,
                            settings.max_import_seconds,
                            deadline,
                        )
                    },
                )?;
                ensure_not_cancelled(progress)?;
            }
        }

        ensure_not_cancelled(progress)?;
        if let Some(parent) = pending_output.output_path().parent() {
            fs::create_dir_all(parent)?;
        }
        if transcode {
            let total_frames = inspection
                .frame_count
                .and_then(|count| u64::try_from(count).ok());
            progress.report(progress_update("transcoding", 0, total_frames));
            // A transcode decodes every packet of both selected tracks. A
            // separate full validation would perform the same whole-source
            // work immediately before the transcoder does it again.
            let mut progress_error = None;
            let transcode_result = {
                let progress_interrupt = ImportProgressInterrupt::new(progress);
                let mut report_frame = |completed| {
                    if progress_error.is_some() {
                        return;
                    }
                    match ImportProgressUpdate::new("transcoding", completed, total_frames) {
                        Ok(update) => progress_interrupt.report(update),
                        Err(error) => progress_error = Some(error),
                    }
                };
                let mut transcode_options = settings.transcode_options(deadline);
                transcode_options.interrupt = Some(&progress_interrupt);
                transcode_options.frame_progress = Some(&mut report_frame);
                acacia_video_ffmpeg::transcode_path(
                    source_path,
                    pending_output.transcoded_media_path(),
                    &mut transcode_options,
                )
            };
            transcode_result.map_err(|error| {
                video_work_error(
                    error,
                    "transcode",
                    source_path,
                    settings.max_import_seconds,
                    deadline,
                )
            })?;
            if let Some(error) = progress_error {
                return Err(AssetRegistryError::Import(format!(
                    "video frame count contradicted its demuxer total: {error}"
                )));
            }
            runtime_profile::validate(
                pending_output.transcoded_media_path(),
                true,
                deadline,
                progress,
            )
            .map_err(|error| {
                video_work_error(
                    error,
                    "transcoded runtime validation",
                    source_path,
                    settings.max_import_seconds,
                    deadline,
                )
            })?;
            pending_output.wrap_transcoded(progress)?;
        } else {
            copy_with_cancellation(source_path, pending_output.path(), progress)?;
        }
        ensure_not_cancelled(progress)?;
        progress.report(progress_update("publishing", 0, None));
        ensure_not_cancelled(progress)?;
        let output_path = pending_output.publish()?;

        Ok(ImportResult::single(
            ctx.asset_id(),
            <acacia_video::VideoClip as acacia_core::Asset>::TYPE_NAME,
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

struct ImportProgressInterrupt<'progress> {
    progress: RefCell<&'progress mut dyn ImportProgressSink>,
    interrupted: Cell<bool>,
}

impl<'progress> ImportProgressInterrupt<'progress> {
    fn new(progress: &'progress mut dyn ImportProgressSink) -> Self {
        Self {
            progress: RefCell::new(progress),
            interrupted: Cell::new(false),
        }
    }

    fn report(&self, update: ImportProgressUpdate) {
        self.progress.borrow_mut().report(update);
    }
}

impl DecodeInterrupt for ImportProgressInterrupt<'_> {
    fn interrupt(&self) {
        self.interrupted.set(true);
    }

    fn is_interrupted(&self) -> bool {
        self.interrupted.get() || self.progress.borrow().is_cancelled()
    }
}

fn ensure_not_cancelled(progress: &dyn ImportProgressSink) -> Result<(), AssetRegistryError> {
    if progress.is_cancelled() {
        Err(AssetRegistryError::Import(
            "video import was cancelled".to_string(),
        ))
    } else {
        Ok(())
    }
}

fn copy_with_cancellation(
    source_path: &Path,
    output_path: &Path,
    progress: &dyn ImportProgressSink,
) -> Result<(), AssetRegistryError> {
    let mut source = fs::File::open(source_path)?;
    let mut output = fs::File::create(output_path)?;
    copy_stream_with_cancellation(&mut source, &mut output, progress)
}

fn copy_stream_with_cancellation(
    source: &mut fs::File,
    output: &mut fs::File,
    progress: &dyn ImportProgressSink,
) -> Result<(), AssetRegistryError> {
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        ensure_not_cancelled(progress)?;
        let read = source.read(&mut buffer)?;
        if read == 0 {
            return Ok(());
        }
        output.write_all(&buffer[..read])?;
    }
}

fn progress_update(stage: &str, completed: u64, total: Option<u64>) -> ImportProgressUpdate {
    ImportProgressUpdate::new(stage, completed, total)
        .expect("video progress never exceeds its stated frame total")
}

/// A sibling artifact that becomes visible only after every byte is written.
struct PendingVideoOutput {
    temporary_path: Option<PathBuf>,
    transcoded_media_path: PathBuf,
    output_path: PathBuf,
}

impl PendingVideoOutput {
    fn new(output_path: PathBuf, asset_id: acacia_core::AssetId) -> std::io::Result<Self> {
        let temporary_path = temporary_output_path(&output_path, asset_id);
        let transcoded_media_path = temporary_transcoded_media_path(&output_path, asset_id);
        remove_stale_file(&temporary_path)?;
        remove_stale_file(&transcoded_media_path)?;
        Ok(Self {
            temporary_path: Some(temporary_path),
            transcoded_media_path,
            output_path,
        })
    }

    fn path(&self) -> &Path {
        self.temporary_path
            .as_deref()
            .expect("a pending video output keeps its path until publication")
    }

    fn transcoded_media_path(&self) -> &Path {
        &self.transcoded_media_path
    }

    fn output_path(&self) -> &Path {
        &self.output_path
    }

    fn wrap_transcoded(&self, progress: &dyn ImportProgressSink) -> Result<(), AssetRegistryError> {
        let payload_len = fs::metadata(&self.transcoded_media_path)?.len();
        let header = acacia_video::canonical_video_artifact_header_v1(payload_len);
        let mut media = fs::File::open(&self.transcoded_media_path)?;
        let mut artifact = fs::File::create(self.path())?;
        artifact.write_all(&header)?;
        copy_stream_with_cancellation(&mut media, &mut artifact, progress)?;
        artifact.flush()?;
        fs::remove_file(&self.transcoded_media_path)?;
        Ok(())
    }

    fn publish(mut self) -> std::io::Result<PathBuf> {
        let temporary_path = self
            .temporary_path
            .take()
            .expect("a pending video output is published once");
        if let Err(error) = fs::rename(&temporary_path, &self.output_path) {
            self.temporary_path = Some(temporary_path);
            return Err(error);
        }
        Ok(self.output_path.clone())
    }
}

impl Drop for PendingVideoOutput {
    fn drop(&mut self) {
        if let Some(path) = self.temporary_path.as_ref() {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_file(&self.transcoded_media_path);
    }
}

fn temporary_output_path(output_path: &Path, asset_id: acacia_core::AssetId) -> PathBuf {
    output_path.with_file_name(format!(".{asset_id}.video-import"))
}

fn default_backend_registry() -> Result<&'static BackendRegistry, AssetRegistryError> {
    acacia_video::default_registry()
        .map_err(|error| AssetRegistryError::Import(format!("video backends: {error}")))
}

fn temporary_transcoded_media_path(output_path: &Path, asset_id: acacia_core::AssetId) -> PathBuf {
    output_path.with_file_name(format!(".{asset_id}.video-transcode"))
}

fn remove_stale_file(path: &Path) -> std::io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn import_deadline(seconds: f64) -> Result<Option<Instant>, AssetRegistryError> {
    if seconds == 0.0 {
        return Ok(None);
    }
    let duration = Duration::try_from_secs_f64(seconds).map_err(|_| {
        AssetRegistryError::Import("video import budget is outside the platform range".into())
    })?;
    Instant::now()
        .checked_add(duration)
        .map(Some)
        .ok_or_else(|| {
            AssetRegistryError::Import("video import budget is outside the platform range".into())
        })
}

fn video_work_error(
    error: acacia_video::VideoError,
    stage: &str,
    source: &Path,
    budget_seconds: f64,
    deadline: Option<Instant>,
) -> AssetRegistryError {
    if matches!(&error, acacia_video::VideoError::Interrupted)
        && deadline.is_some_and(|deadline| Instant::now() >= deadline)
    {
        return AssetRegistryError::Import(format!(
            "video import exceeded its {budget_seconds} second budget during {stage} for '{}'",
            source.display()
        ));
    }
    AssetRegistryError::Import(format!(
        "video {stage} failed for '{}': {error}",
        source.display()
    ))
}

/// Whether this source needs the canonical-profile writer rather than a copy.
fn should_transcode(
    mode: VideoImportMode,
    inspection: &SourceInspection,
    source_profile: Option<&SourceVideoProfile>,
    options: &TranscodeOptions<'_>,
) -> bool {
    match mode {
        VideoImportMode::Preserve => false,
        VideoImportMode::Transcode => true,
        VideoImportMode::Auto => {
            let audio_is_playable = inspection
                .audio
                .as_ref()
                .map(|audio| audio.codec.is_playable())
                .unwrap_or(true);
            !inspection.codec.is_playable()
                || !audio_is_playable
                || source_profile.is_some_and(|profile| !profile.is_canonical())
                || inspection.width > options.max_width
                || inspection.height > options.max_height
        }
    }
}

/// Refuse a source no player could decode, naming what about it is the
/// problem.
///
/// The question is asked of the registry's *terminal* backend rather than of
/// the whole registry, and the difference matters: `BackendRegistry::open`
/// reports what this machine happens to have, so a source only a hardware
/// backend accepts would import on a workstation with that hardware and fail
/// on every machine without it. The terminal backend turns on the media alone,
/// so where it declines no device would have succeeded.
///
/// Audio is asked about only when the container carries some. A clip with a
/// soundtrack no backend decodes is refused rather than imported to play
/// silently -- the sound is part of what the author put in the file.
fn refuse_unplayable_profile(
    inspection: &SourceInspection,
    terminal_backend: &dyn DecodeBackend,
) -> Result<(), AssetRegistryError> {
    let request = DecodeRequest::new(
        inspection.codec.clone(),
        inspection.container.clone(),
        inspection.width,
        inspection.height,
    );
    let request = match &inspection.audio {
        Some(audio) => request.with_audio(Some(audio.codec.clone())),
        None => request,
    };

    match terminal_backend.probe(&request) {
        Ok(()) => Ok(()),
        Err(reason) => Err(AssetRegistryError::Import(format!(
            "video refused: no engine backend can play it -- {} ({})",
            reason,
            describe(inspection, &reason)
        ))),
    }
}

fn refuse_noncanonical_pixel_format(
    source_profile: Option<&SourceVideoProfile>,
) -> Result<(), AssetRegistryError> {
    if let Some(profile) = source_profile.filter(|profile| !profile.is_canonical()) {
        return Err(AssetRegistryError::Import(format!(
            "video refused: the codec is av1 with pixel format {}; engine backends accept only 8-bit 4:2:0",
            profile.pixel_format()
        )));
    }
    Ok(())
}

/// The part of the profile the refusal is about, so the message names the file
/// rather than only the rule.
fn describe(inspection: &SourceInspection, reason: &Unsupported) -> String {
    match reason {
        Unsupported::AudioCodec(codec) => format!("the soundtrack is {codec}"),
        Unsupported::Container(container) => format!("the container is {container}"),
        _ => format!(
            "the file is {} video in a {} container",
            inspection.codec, inspection.container
        ),
    }
}

#[cfg(test)]
#[path = "tests/video_importer/mod.rs"]
mod tests;
