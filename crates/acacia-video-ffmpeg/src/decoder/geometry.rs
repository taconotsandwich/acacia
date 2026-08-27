//! What a container says about the shape of a picture, read out of FFmpeg.
//!
//! This backend is the asymmetric half of the engine's geometry story and the
//! only one that can be. FFmpeg exposes the display matrix, the pixel aspect
//! ratio, and the field order; the runtime's AV1 backend can reach none of the
//! three, because Symphonia surfaces no geometry and `re_rav1d` keeps AV1's
//! own render size private. Carrying the same [`DisplayGeometry`] from both is
//! what stops that difference becoming two different vocabularies.

use acacia_video::{CropRect, DisplayGeometry, Rotation, VideoError};
use ffmpeg_next as ff;

/// A display matrix as FFmpeg stores it: nine 32-bit fixed-point entries,
/// little-endian, in `libavutil/display.h`'s order.
///
/// The map is a row vector times the matrix, so the columns that matter are
/// `(a, b)` -- where the coded x axis lands -- and `(c, d)` -- where the coded
/// y axis does. `u`, `v` and `w` are the projective row, which container
/// metadata never uses for anything but `(0, 0, 1)`.
///
/// `a`, `b`, `c` and `d` are 16.16; the scale they encode is discarded here,
/// since a display matrix that scales is expressing a display size, and the
/// pixel aspect ratio is where this backend reads that from.
fn display_matrix(bytes: &[u8]) -> Option<[f32; 4]> {
    if bytes.len() < 36 {
        return None;
    }
    let entry = |index: usize| {
        let start = index * 4;
        let raw = i32::from_le_bytes([
            bytes[start],
            bytes[start + 1],
            bytes[start + 2],
            bytes[start + 3],
        ]);
        raw as f32 / 65_536.0
    };
    Some([entry(0), entry(1), entry(3), entry(4)])
}

/// The rotation and mirror a display matrix expresses, or `None` when it
/// expresses something this engine does not do.
///
/// A negative determinant is a reflection, and every reflection is a mirror
/// followed by a rotation -- so the mirror is factored out first and the
/// remainder is asked for its angle. That order is the one
/// [`DisplayGeometry`] composes in, which is why it is the order used here
/// rather than the other one.
fn rotation_and_mirror(matrix: [f32; 4]) -> Option<(Rotation, bool)> {
    let [a, b, c, d] = matrix;
    let determinant = a * d - c * b;
    if !determinant.is_finite() || determinant == 0.0 {
        return None;
    }
    let mirrored = determinant < 0.0;
    // Where the coded x axis lands once the mirror is taken back out. y grows
    // downward in picture coordinates, so a clockwise turn is a positive
    // `atan2` and no sign has to be argued about twice.
    let (x, y) = if mirrored { (-a, -b) } else { (a, b) };
    let degrees = (y as f64).atan2(x as f64).to_degrees();
    Rotation::from_degrees_clockwise(degrees).map(|rotation| (rotation, mirrored))
}

/// The display matrix attached to a stream, if any.
///
/// Stream side data rather than frame side data because rotation is a property
/// of the track: MP4 stores it in `tkhd`, Matroska in the track's projection
/// elements, and both are read once at open. A decoder may also propagate it
/// per frame, which would be the same nine numbers arriving more often.
pub(super) fn stream_geometry(stream: &ff::format::stream::Stream<'_>) -> DisplayGeometry {
    let mut geometry = DisplayGeometry::default();
    for side_data in stream.side_data() {
        if side_data.kind() != ff::codec::packet::side_data::Type::DisplayMatrix {
            continue;
        }
        let Some((rotation, mirrored)) =
            display_matrix(side_data.data()).and_then(rotation_and_mirror)
        else {
            // A matrix naming an angle that is not a quarter turn is left
            // alone rather than rounded to the nearest one: presenting a
            // 30-degree rotation upright is wrong, and presenting it at 0 or
            // 90 is a picture nobody authored. The editor shows the coded
            // frame and the metadata is visibly ignored.
            continue;
        };
        geometry.rotation = rotation;
        geometry.mirrored = mirrored;
    }
    geometry
}

/// The geometry of one decoded frame: the stream's rotation, plus the pixel
/// aspect ratio and clean aperture the frame itself carries.
///
/// The two are read from different places because they change at different
/// rates. Rotation belongs to the track; the sample aspect ratio and the coded
/// size can both move mid-stream, and FFmpeg reports each frame's own.
pub(super) fn frame_geometry(
    stream: DisplayGeometry,
    decoded: &ff::frame::Video,
) -> Result<DisplayGeometry, VideoError> {
    if decoded.is_interlaced() {
        // Refused by name rather than presented as a comb. Deinterlacing is a
        // filter this engine does not have, and weaving two fields into one
        // frame and calling it progressive is the failure it would produce
        // silently. AV1 has no field coding at all, so this is a shape of
        // media only the editor can meet -- which is also why the message
        // points at transcoding rather than at a setting.
        return Err(VideoError::Unsupported(
            "interlaced video is not supported; transcode to progressive first".into(),
        ));
    }
    let aspect = decoded.aspect_ratio();
    let pixel_aspect_ratio = match (aspect.numerator(), aspect.denominator()) {
        // Zero over anything is FFmpeg's "unspecified", which means square.
        (0, _) | (_, 0) => 1.0,
        (numerator, denominator) => numerator as f32 / denominator as f32,
    };
    Ok(DisplayGeometry {
        pixel_aspect_ratio: if pixel_aspect_ratio.is_finite() && pixel_aspect_ratio > 0.0 {
            pixel_aspect_ratio
        } else {
            1.0
        },
        // The clean aperture is not read, and saying so is worth more than a
        // field that is always whole. FFmpeg applies `clap` and Matroska's
        // `PixelCrop` to the frame it hands back rather than reporting them,
        // so a cropped source arrives already cropped and a rectangle stated
        // here would trim it a second time. `CropRect` exists for the backends
        // that report instead of applying -- a hardware decoder handing back
        // its own surface is the case it is waiting for.
        crop: CropRect::FULL,
        ..stream
    })
}

#[cfg(test)]
#[path = "../tests/geometry/mod.rs"]
mod tests;
