// ui/ui_composite.wgsl -- putting an isolated UI layer's surface back where it
// came from.
//
// A layer draws into a surface of its own, at its own origin, and this is what
// draws that surface onto whatever the layer sits in. The quad is positioned in
// the parent's own space -- the same space the layer's batches would have been
// drawn in had they not been isolated -- so a nested layer composites into its
// parent's surface exactly the way a top level one composites into the target.
//
// The surface is padded up to a block, so only the corner of it holds the
// layer: `uv` says which corner, and nothing else in the pipeline needs to know
// the surface is larger than the layer that drew into it.
//
// Colour is premultiplied. A layer's batches blend onto a transparent surface,
// which leaves premultiplied pixels behind, so the composite blends with OVER
// on colour that is already multiplied through by its own alpha.

struct UiComposite {
    // The parent's own view matrix: the layer lands where its batches would.
    view: mat4x4<f32>,
    // The layer's bounds in the parent's space: origin then size.
    dest: vec4<f32>,
    // The corner of the surface the layer drew into: min then max.
    uv: vec4<f32>,
}

@group(0) @binding(0) var<uniform> composite: UiComposite;
@group(0) @binding(1) var layer_texture: texture_2d<f32>;
@group(0) @binding(2) var layer_sampler: sampler;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

// The unit quad both entry points expand, as two triangles over six vertices.
fn quad_corner(vertex_index: u32) -> vec2<f32> {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    return corners[vertex_index % 6u];
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let corner = quad_corner(vertex_index);
    let position = composite.dest.xy + corner * composite.dest.zw;
    var out: VertexOutput;
    out.clip_position = composite.view * vec4<f32>(position, 0.0, 1.0);
    out.uv = composite.uv.xy + corner * (composite.uv.zw - composite.uv.xy);
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    return textureSample(layer_texture, layer_sampler, in.uv);
}

// Emptying a surface before the layer draws into it.
//
// A graph surface arrives either cleared to the graph's clear colour or holding
// whatever the pool left in it, and neither is the transparent black a layer
// has to start from. This writes that transparent black over the whole surface
// with blending off, which is the one thing a clear would have done.
@vertex
fn vs_clear(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let corner = quad_corner(vertex_index);
    return vec4<f32>(corner * 2.0 - vec2<f32>(1.0, 1.0), 0.0, 1.0);
}

@fragment
fn fs_clear() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 0.0);
}
