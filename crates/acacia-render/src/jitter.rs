//! The sub-pixel jitter of a view's projection, which the features that
//! resolve over frames accumulate: each frame of a view with a history
//! offsets its projection to the next point of a Halton (2, 3) sequence,
//! within half a render pixel of the pixel centre.

use glam::{Mat4, Vec2};

/// The phases a view not upscaled jitters through. A view upscaled `r`
/// times goes through `ceil(JITTER_PHASES r²)`, so each output pixel gathers
/// as many samples.
pub const JITTER_PHASES: u32 = 8;

/// The number of phases the jitter of a view rendered at `render_size` and
/// shown at `output_size` goes through.
pub fn jitter_phase_count(render_size: (u32, u32), output_size: (u32, u32)) -> u32 {
    let upscale = |render: u32, output: u32| output as f32 / render.max(1) as f32;
    let upscale = upscale(render_size.0, output_size.0)
        .max(upscale(render_size.1, output_size.1))
        .max(1.0);
    (JITTER_PHASES as f32 * upscale * upscale).ceil() as u32
}

/// The jitter of frame `frame_index` of a view going through `phases`, in
/// render pixels from the pixel centre, x right and y down.
pub fn jitter_pixels(frame_index: u64, phases: u32) -> Vec2 {
    let index = (frame_index % u64::from(phases.max(1))) as u32 + 1;
    Vec2::new(radical_inverse(index, 2), radical_inverse(index, 3)) - 0.5
}

/// `pixels` of jitter in a view of `render_size` pixels, in clip space, x
/// right and y up.
pub fn jitter_clip(pixels: Vec2, render_size: (u32, u32)) -> Vec2 {
    Vec2::new(
        2.0 * pixels.x / render_size.0.max(1) as f32,
        -2.0 * pixels.y / render_size.1.max(1) as f32,
    )
}

/// `projection` with its image offset by `jitter`, in clip space.
pub fn jitter_projection(projection: Mat4, jitter: Vec2) -> Mat4 {
    Mat4::from_translation(jitter.extend(0.0)) * projection
}

/// The `index`th point of the van der Corput sequence in `base`, the
/// Halton sequence's coordinate for that base.
fn radical_inverse(mut index: u32, base: u32) -> f32 {
    let mut scale = 1.0;
    let mut point = 0.0;
    while index > 0 {
        scale /= base as f32;
        point += scale * (index % base) as f32;
        index /= base;
    }
    point
}

#[cfg(test)]
#[path = "tests/jitter/mod.rs"]
mod tests;
