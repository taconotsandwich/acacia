// common/lod_dither.wgsl - Dithered LOD crossfade
#import "noise.wgsl"

/// Returns true if the fragment should be discarded during LOD transition.
/// `screen_pos` is the fragment's screen position (e.g. from @builtin(position)).
/// `factor` is the crossfade factor [0.0, 1.0] where 0 = fully visible, 1 = fully discarded.
fn lod_dither_discard(screen_pos: vec2<f32>, factor: f32) -> bool {
    if factor <= 0.0 {
        return false;
    }
    if factor >= 1.0 {
        return true;
    }
    let noise = interleaved_gradient_noise(screen_pos);
    return noise < factor;
}
