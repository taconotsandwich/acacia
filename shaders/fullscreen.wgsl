// fullscreen.wgsl - Fullscreen triangle generated from vertex_index, on the
// far plane so a pass can depth-test it against the scene's depth.
#import "common/fullscreen.wgsl"

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> FullscreenOutput {
    return fullscreen_vertex(vertex_index, 1.0);
}
