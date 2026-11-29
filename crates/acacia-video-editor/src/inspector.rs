//! The inspector rows of a video source or an imported `VideoClip`.
//!
//! The editor deliberately does not expose import knobs here: the current
//! video importer has no user-editable settings, so the rows are metadata only.

use std::path::Path;

use acacia_editor::package::{AssetKindClaim, AssetKindProvider};
use acacia_editor::project::registry_source_file;
use acacia_editor::state::InspectorField;

const VIDEO_ASSETS: AssetKindProvider = AssetKindProvider {
    package: "acacia-video",
    // A video source is not an `.acaciadata` document, so no type header
    // routes a field edit here.
    claim: AssetKindClaim::Nothing,
    inspector_fields: video_inspector_fields,
};

/// Read-only preview metadata for a video source or imported `VideoClip`.
fn video_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
    kind: &str,
) -> Vec<InspectorField> {
    let source_path = registry_path.split('#').next().unwrap_or(registry_path);
    let extension = Path::new(source_path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let video_extension = acacia_video::IMPORTABLE_VIDEO_EXTENSIONS.contains(&extension.as_str());
    if kind != "acacia.video.videoclip" && !video_extension {
        return Vec::new();
    }

    let Some(source_file) = registry_source_file(project_dir, registry_path) else {
        return vec![InspectorField::new(
            "Video Preview",
            "Status",
            "Source file missing",
        )];
    };
    let clip = acacia_video_ffmpeg::probe_path(&source_file);

    match clip {
        Ok(clip) => {
            let audio = clip.audio.as_ref().map_or_else(
                || "No".to_string(),
                |track| {
                    format!(
                        "Yes, {}, {} Hz, {} channel{}",
                        track.codec.as_str(),
                        track.sample_rate,
                        track.channels,
                        if track.channels == 1 { "" } else { "s" }
                    )
                },
            );
            vec![
                InspectorField::new("Video Preview", "Status", "Ready"),
                InspectorField::new("Video Preview", "Codec", clip.codec.to_string()),
                InspectorField::new("Video Preview", "Container", clip.container.to_string()),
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
                InspectorField::new(
                    "Video Preview",
                    "Frames",
                    clip.frame_count
                        .map_or_else(|| "Unknown".to_string(), |count| count.to_string()),
                ),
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

#[cfg(test)]
#[path = "tests/inspector/mod.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(VIDEO_ASSETS);
}
