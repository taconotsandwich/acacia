// common/lod_dither.wgsl - Dithered LOD crossfade
#import "noise.wgsl"

/// Returns true if the fragment should be discarded during LOD transition.
/// `screen_pos` is the fragment's screen position (e.g. from @builtin(position)).
/// `factor` is the draw's signed crossfade factor. `0` keeps every pixel. A
/// positive factor `f` in `(0, 1]` is the outgoing level's: it discards that
/// share of the pixels, all of them at `1`. The incoming level draws with
/// `-f` and keeps exactly the pixels `f` discards, so the two draws of a
/// crossfading entity cover each pixel once.
fn lod_dither_discard(screen_pos: vec2<f32>, factor: f32) -> bool {
    if factor == 0.0 {
        return false;
    }
    if factor >= 1.0 {
        return true;
    }
    let noise = interleaved_gradient_noise(screen_pos);
    if factor > 0.0 {
        return noise < factor;
    }
    return noise >= -factor;
}
