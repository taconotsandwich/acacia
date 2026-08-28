use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};
use acacia_video::{DecodeRequest, Unsupported};
use acacia_video_ffmpeg::SourceInspection;

use crate::video_import_settings::{
    decode_video_settings, video_import_settings_schema, VideoValidation,
};

/// Validates video through the editor's FFmpeg decoder and preserves its
/// compressed container bytes.
pub struct VideoImporter;

impl Importer for VideoImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "video",
            // v3: the importer refuses a source before decoding it, on its
            // stated limits and on whether any player could decode its
            // profile. A cached output from v2 was published under neither
            // question, so it is re-evaluated rather than trusted.
            "v3",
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

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source_path = Path::new(ctx.source_path());

        let settings = decode_video_settings(ctx.settings())?;

        // Three questions in the order that costs least. What does the header
        // claim? Is the claim within the limits? Would any player decode it?
        // Only then is the whole source decoded, which is the expensive answer,
        // the only one that has to hold a picture in memory, and the only one a
        // project can turn off.
        let inspection = acacia_video_ffmpeg::inspect_path(source_path).map_err(|error| {
            AssetRegistryError::Import(format!("video could not be read: {error}"))
        })?;
        settings
            .limits()
            .check(&inspection)
            .map_err(|error| AssetRegistryError::Import(format!("video refused: {error}")))?;
        if settings.reject_unsupported_profile {
            refuse_unplayable_profile(&inspection)?;
        }

        if settings.validation == VideoValidation::Full {
            acacia_video_ffmpeg::validate_path(source_path).map_err(|error| {
                AssetRegistryError::Import(format!("video decode failed: {error}"))
            })?;
        }

        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source_path, &output_path)?;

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
fn refuse_unplayable_profile(inspection: &SourceInspection) -> Result<(), AssetRegistryError> {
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

    let registry = acacia_video::default_registry()
        .map_err(|error| AssetRegistryError::Import(format!("video backends: {error}")))?;
    match registry.terminal().probe(&request) {
        Ok(()) => Ok(()),
        Err(reason) => Err(AssetRegistryError::Import(format!(
            "video refused: no engine backend can play it -- {} ({})",
            reason,
            describe(inspection, &reason)
        ))),
    }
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
