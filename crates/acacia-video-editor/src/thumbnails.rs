//! The asset browser's preview of a video: its poster, the clip's first frame.

use std::path::Path;

use acacia_editor::package::ThumbnailDecoder;
use image::RgbaImage;

const VIDEO_POSTERS: ThumbnailDecoder = ThumbnailDecoder {
    package: "acacia-video",
    claims: is_video_asset,
    decode: decode_video_poster,
};

/// Whether `asset` is a video clip whose poster frame can be decoded: the
/// importer-assigned `VideoClip` kind, or a project video extension before the
/// asset DB has stamped the kind.
///
/// GIF belongs here because the video importer turns author animation into the
/// canonical clip profile before any runtime decoder sees it. The extensions
/// are FFmpeg's reach, not the engine's: `VIDEO_LOADER_EXTENSIONS` names the
/// three containers a player can open, and a poster is decoded by
/// `acacia-video-ffmpeg`, which reads every format the importer accepts.
fn is_video_asset(kind: &str, path: &str) -> bool {
    if kind == "acacia.video.videoclip" {
        return true;
    }
    let path = path.split('#').next().unwrap_or(path);
    path.rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .is_some_and(|extension| {
            acacia_video::IMPORTABLE_VIDEO_EXTENSIONS.contains(&extension.as_str())
        })
}

/// A clip's first frame, decoded through FFmpeg at full size.
fn decode_video_poster(source: &Path) -> Option<RgbaImage> {
    let frame = acacia_video_ffmpeg::poster_frame_from_path(source).ok()?;
    if frame.width == 0 || frame.height == 0 {
        return None;
    }
    let rgba = frame.to_rgba8().ok()?;
    RgbaImage::from_raw(frame.width, frame.height, rgba)
}

#[cfg(test)]
#[path = "tests/thumbnails/mod.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(VIDEO_POSTERS);
}
