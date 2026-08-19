use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};

/// Validates video through FFmpeg and preserves its compressed container bytes.
pub struct VideoImporter;

impl Importer for VideoImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "video",
            "v2",
            "acacia-video",
            acacia_video::IMPORTABLE_VIDEO_EXTENSIONS,
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        Ok(acacia_asset::ImportAnalysis::new(
            self.metadata().algorithm_version,
        )?)
    }

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source_path = Path::new(ctx.source_path());
        acacia_video::VideoClip::validate_path(source_path)
            .map_err(|error| AssetRegistryError::Import(format!("video decode failed: {error}")))?;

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

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    const WEBM: &[u8] = include_bytes!("../../acacia-video/src/decode/fixtures/tiny_av1_opus.webm");

    fn make_temp_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("acacia-video-import-{tag}-{}", AssetId::new()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn metadata_claims_compressed_video_containers() {
        assert_eq!(VideoImporter.metadata().algorithm_version, "v2");
        assert_eq!(
            VideoImporter.metadata().extensions,
            acacia_video::IMPORTABLE_VIDEO_EXTENSIONS
        );
    }

    #[test]
    fn import_preserves_compressed_container() {
        let source_dir = make_temp_dir("source");
        let cache_dir = make_temp_dir("cache");
        let source_file = source_dir.join("clip.webm");
        fs::write(&source_file, WEBM).expect("write source");

        let ctx = crate::test_support::execute_request(
            AssetId::new(),
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );
        let result = VideoImporter.execute(&ctx).expect("import succeeds");
        assert_eq!(result.outputs[0].type_name, "acacia.video.videoclip");

        let cached = fs::read(&result.outputs[0].output_path).expect("read cached video");
        assert_eq!(cached, WEBM);
        let clip = acacia_video::VideoClip::from_bytes(&cached).expect("cached video loads");
        assert_eq!(clip.codec, "av1");

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_rejects_empty_file() {
        let source_dir = make_temp_dir("empty-source");
        let cache_dir = make_temp_dir("empty-cache");
        let source_file = source_dir.join("empty.avi");
        fs::write(&source_file, b"").expect("write source");

        let ctx = crate::test_support::execute_request(
            AssetId::new(),
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );
        assert!(VideoImporter.execute(&ctx).is_err());

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
