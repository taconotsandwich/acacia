// shaders/debug/gizmo_solid.wgsl - Instanced translucent solid triangles for filled gizmos and delta pies.

struct GizmoViewUniform {
    view_projection: mat4x4<f32>,
    viewport_size: vec2<f32>,
    inv_viewport: vec2<f32>,
};

@group(0) @binding(0) var<uniform> view: GizmoViewUniform;

struct TriangleInstanceInput {
    @location(0) p0: vec4<f32>,
    @location(1) p1: vec4<f32>,
    @location(2) p2: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) flags_mask: vec4<u32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) occluded_alpha: f32,
};

struct ReactiveOutput {
    @location(0) color: vec4<f32>,
    @location(1) reactive: vec4<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    inst: TriangleInstanceInput,
) -> VertexOutput {
    var pos = inst.p0.xyz;
    switch (vertex_index % 3u) {
        case 1u: { pos = inst.p1.xyz; }
        case 2u: { pos = inst.p2.xyz; }
        default: {}
    }
    var out: VertexOutput;
    out.clip_position = view.view_projection * vec4<f32>(pos, 1.0);
    out.color = inst.color;
    out.occluded_alpha = f32((inst.flags_mask.x >> 16u) & 255u) / 255.0;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return in.color;
}

@fragment
fn fs_occluded(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color.rgb, in.color.a * in.occluded_alpha);
}

@fragment
fn fs_reactive(in: VertexOutput) -> ReactiveOutput {
    return ReactiveOutput(in.color, vec4<f32>(1.0, 1.0, 1.0, in.color.a));
}

@fragment
fn fs_occluded_reactive(in: VertexOutput) -> ReactiveOutput {
    let c = vec4<f32>(in.color.rgb, in.color.a * in.occluded_alpha);
    return ReactiveOutput(c, vec4<f32>(1.0, 1.0, 1.0, c.a));
}
