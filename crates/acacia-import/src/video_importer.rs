use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};
use acacia_video::{write_baked, VideoClip};

/// Importer for video containers.
///
/// Decodes the source to RGBA frames (and PCM audio, if present) at build time
/// and writes the engine-native `AVID` baked blob, so the runtime loads it with
/// a single parse and zero codec work. Mirrors the audio importer's wrap-to-
/// cache approach.
///
/// Only `.avi` (Motion-JPEG) is claimed by extension by default: `.gif` is owned
/// by the image importer (GIFs are typically sprites/textures), and a GIF can
/// still be loaded directly as a video at runtime via the sniffing loader. With
/// the `codec-ffmpeg` feature on, `.webm` and `.mp4` are claimed as well. The
/// `import` step itself sniffs the bytes, so it bakes whichever container it is
/// handed.
pub struct VideoImporter;

impl Importer for VideoImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "video",
            "v1",
            "acacia-video",
            {
                #[cfg(feature = "codec-ffmpeg")]
                {
                    ["avi", "webm", "mp4"].as_slice()
                }
                #[cfg(not(feature = "codec-ffmpeg"))]
                {
                    ["avi"].as_slice()
                }
            },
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
        let source = Path::new(ctx.source_path());
        let bytes = fs::read(source)?;
        if bytes.is_empty() {
            return Err(AssetRegistryError::Import(
                "video file is empty".to_string(),
            ));
        }

        let clip = decode_clip(&bytes)?;
        let baked = write_baked(&clip);

        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output_path, &baked)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            "VideoClip",
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

/// Decode a source container (sniffed) into a clip.
fn decode_clip(bytes: &[u8]) -> Result<VideoClip, AssetRegistryError> {
    let result = if bytes.starts_with(b"GIF8") {
        VideoClip::from_gif_bytes(bytes)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
        VideoClip::from_avi_bytes(bytes)
    } else {
        // WebM/Matroska EBML magic, or MP4/MOV `ftyp` box (feature `codec-ffmpeg`).
        // The importer bakes an eager AVID blob, so it drains the streaming ffmpeg
        // decoder in full here (the runtime load path keeps such containers
        // compressed; baking is a separate build-time concern).
        #[cfg(feature = "codec-ffmpeg")]
        if bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
            || (bytes.len() >= 12 && &bytes[4..8] == b"ftyp")
        {
            let decoder = acacia_video::FfmpegDecoder::from_bytes(bytes)
                .map_err(|err| AssetRegistryError::Import(format!("video decode failed: {err}")))?;
            let codec = decoder.codec();
            return VideoClip::from_decoder(decoder, codec)
                .map_err(|err| AssetRegistryError::Import(format!("video decode failed: {err}")));
        }
        return Err(AssetRegistryError::Import(
            "unrecognized video container (expected GIF or AVI/Motion-JPEG)".to_string(),
        ));
    };
    result.map_err(|err| AssetRegistryError::Import(format!("video decode failed: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_video::{parse_baked, BAKED_MAGIC};
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba, RgbaImage};

    fn make_temp_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("acacia-video-import-{tag}-{}", AssetId::new()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn gif_bytes(frames: &[[u8; 3]]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            encoder.set_repeat(Repeat::Infinite).unwrap();
            for rgb in frames {
                let image = RgbaImage::from_pixel(4, 4, Rgba([rgb[0], rgb[1], rgb[2], 255]));
                encoder
                    .encode_frame(Frame::from_parts(
                        image,
                        0,
                        0,
                        Delay::from_numer_denom_ms(100, 1),
                    ))
                    .unwrap();
            }
        }
        bytes
    }

    #[test]
    fn extensions_claim_video_containers_without_gif() {
        let extensions = VideoImporter.metadata().extensions;
        assert!(extensions.iter().any(|extension| extension == "avi"));
        assert!(!extensions.iter().any(|extension| extension == "gif"));
    }

    #[test]
    fn import_writes_avid_blob() {
        let source_dir = make_temp_dir("src");
        let cache_dir = make_temp_dir("cache");
        // The importer sniffs bytes, so a GIF source still exercises the full
        // decode -> bake path (AVI construction needs no special fixture here).
        let source_file = source_dir.join("clip.gif");
        fs::write(&source_file, gif_bytes(&[[255, 0, 0], [0, 255, 0]])).expect("write source");

        let ctx = crate::test_support::execute_request(
            AssetId::new(),
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
        );
        let result = VideoImporter.execute(&ctx).expect("import succeeds");
        assert_eq!(result.outputs[0].type_name, "VideoClip");

        let cached = fs::read(&result.outputs[0].output_path).expect("read cached blob");
        assert_eq!(&cached[0..4], BAKED_MAGIC, "importer writes an AVID blob");

        // The blob parses back into a clip with the decoded frames.
        let clip = parse_baked(&cached).expect("baked blob parses");
        assert_eq!(clip.frame_count, 2);
        assert_eq!((clip.width, clip.height), (4, 4));

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_rejects_empty_file() {
        let source_dir = make_temp_dir("empty-src");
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
