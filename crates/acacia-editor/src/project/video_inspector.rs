use std::path::Path;

use crate::state::InspectorField;

#[cfg(feature = "editor-package-acacia-video")]
use super::paths::{resolve_asset_source_file, source_path_from_registry_path};

/// Build read-only preview metadata for a video source or imported `VideoClip`.
///
/// The editor deliberately does not expose import knobs here: the current video
/// importer has no user-editable settings, so preview rows are metadata only.
#[cfg(feature = "editor-package-acacia-video")]
pub(super) fn video_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
    kind: &str,
) -> Vec<InspectorField> {
    let source_path = source_path_from_registry_path(registry_path);
    let extension = Path::new(&source_path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    // An `.avi` source is a video even before the asset DB has stamped it
    // `VideoClip` (the importer claims `.avi`), so admit it by extension too;
    // the body below sniffs the actual container bytes. `.gif` is deliberately
    // not admitted here: it is owned by the image importer (kind `Sprite`) and
    // is inspected as an image, not a video.
    if kind != "VideoClip" && extension != "avi" {
        return Vec::new();
    }

    let Some(source_file) = resolve_asset_source_file(project_dir, &source_path)
        .ok()
        .flatten()
    else {
        return vec![InspectorField::new(
            "Video Preview",
            "Status",
            "Source file missing",
        )];
    };
    let Ok(bytes) = std::fs::read(&source_file) else {
        return vec![InspectorField::new(
            "Video Preview",
            "Status",
            "Source file could not be read",
        )];
    };

    let clip = if bytes.starts_with(acacia_video::BAKED_MAGIC) {
        acacia_video::parse_baked(&bytes)
    } else if bytes.starts_with(b"GIF8") {
        acacia_video::VideoClip::from_gif_bytes(&bytes)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"AVI " {
        acacia_video::VideoClip::from_avi_bytes(&bytes)
    } else {
        return vec![InspectorField::new(
            "Video Preview",
            "Status",
            "Unsupported video container",
        )];
    };

    match clip {
        Ok(clip) => {
            let audio = clip.audio.as_ref().map_or_else(
                || "No".to_string(),
                |track| {
                    format!(
                        "Yes, {} Hz, {} channel{}, {} samples",
                        track.sample_rate,
                        track.channels,
                        if track.channels == 1 { "" } else { "s" },
                        track.samples.len()
                    )
                },
            );
            vec![
                InspectorField::new("Video Preview", "Status", "Ready"),
                InspectorField::new("Video Preview", "Codec", format!("{:?}", clip.codec)),
                InspectorField::new(
                    "Video Preview",
                    "Resolution",
                    format!("{} x {}", clip.width, clip.height),
                ),
                InspectorField::new(
                    "Video Preview",
                    "Duration",
                    format!("{:.3} s", clip.duration),
                ),
                InspectorField::new("Video Preview", "Frames", clip.frames.len().to_string()),
                InspectorField::new(
                    "Video Preview",
                    "Frame Rate",
                    format!("{:.3} fps", clip.frame_rate),
                ),
                InspectorField::new("Video Preview", "Audio", audio),
            ]
        }
        Err(err) => vec![InspectorField::new(
            "Video Preview",
            "Status",
            format!("Decode failed: {err}"),
        )],
    }
}

#[cfg(not(feature = "editor-package-acacia-video"))]
pub(super) fn video_inspector_fields(
    _project_dir: &Path,
    _registry_path: &str,
    _kind: &str,
) -> Vec<InspectorField> {
    Vec::new()
}
