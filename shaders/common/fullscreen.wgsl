// common/fullscreen.wgsl - Fullscreen triangle geometry and UV mapping helpers

struct FullscreenOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

fn fullscreen_clip_xy(vertex_index: u32) -> vec2<f32> {
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    return vec2<f32>(x, y);
}

fn fullscreen_position(vertex_index: u32, depth: f32) -> vec4<f32> {
    return vec4<f32>(fullscreen_clip_xy(vertex_index), depth, 1.0);
}

fn fullscreen_vertex(vertex_index: u32, depth: f32) -> FullscreenOutput {
    let xy = fullscreen_clip_xy(vertex_index);
    var out: FullscreenOutput;
    out.position = vec4<f32>(xy, depth, 1.0);
    out.uv = vec2<f32>((xy.x + 1.0) * 0.5, (1.0 - xy.y) * 0.5);
    return out;
}
