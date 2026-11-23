// Ordered filter stages and the composite that places an isolated UI layer.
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
// on colour that is already multiplied through by its own alpha -- and undoes
// the multiply before it applies a colour transform, because a transform with
// an offset in it is stated about the colour rather than about the coverage.

struct UiComposite {
    // The parent's own view matrix: the layer lands where its batches would.
    view: mat4x4<f32>,
    // The layer's bounds in the parent's space: origin then size.
    dest: vec4<f32>,
    // The corner of the surface the layer drew into: min then max.
    uv: vec4<f32>,
    mask_uv: vec4<f32>,
    // The layer's colour transform, a row per channel: weights then offset.
    // A shadow pass reads its straight tint from the first row.
    color_r: vec4<f32>,
    color_g: vec4<f32>,
    color_b: vec4<f32>,
    // (alpha multiplier, mask mode, unused, unused).
    params: vec4<f32>,
    // One blur step: (du, dv, deviation in steps, taps either side). A shadow
    // pass reads its offset, in surface UV, from the first two.
    blur: vec4<f32>,
}

@group(0) @binding(0) var<uniform> composite: UiComposite;
@group(0) @binding(1) var layer_texture: texture_2d<f32>;
@group(0) @binding(2) var layer_sampler: sampler;
// The mask, when there is one, or a shadow's blurred coverage. A pass that
// reads neither binds its own surface here and never reads it, so one layout
// serves them all.
@group(0) @binding(3) var mask_texture: texture_2d<f32>;

const MASK_ALPHA: f32 = 1.0;
const MASK_LUMINANCE: f32 = 2.0;
// Rec. 709, over the linear colour a surface is sampled in.
const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // Where in the layer's own bounds this pixel is, which is how a mask is
    // read: over the subtree, not over any one box of it.
    @location(1) mask_uv: vec2<f32>,
}

// The unit quad every entry point expands, as two triangles over six vertices.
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
    out.mask_uv = composite.mask_uv.xy + corner * (composite.mask_uv.zw - composite.mask_uv.xy);
    return out;
}

// One pass of a layer's effect chain: the whole surface in, the whole surface
// out. `mask_uv` says where the surface lies over the mask, for a mask step
// that runs before something else in the chain reads its result.
@vertex
fn vs_filter(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let corner = quad_corner(vertex_index);
    var out: VertexOutput;
    out.clip_position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = corner;
    out.mask_uv = composite.mask_uv.xy + corner * (composite.mask_uv.zw - composite.mask_uv.xy);
    return out;
}

@vertex
fn vs_capture(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let corner = quad_corner(vertex_index);
    let source = composite.view * vec4<f32>(composite.dest.xy + corner * composite.dest.zw, 0.0, 1.0);
    var out: VertexOutput;
    out.clip_position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(source.x / source.w * 0.5 + 0.5, 0.5 - source.y / source.w * 0.5);
    out.mask_uv = corner;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if (any(in.uv < composite.uv.xy) || any(in.uv > composite.uv.zw)) {
        return vec4<f32>(0.0);
    }
    let texel = textureSampleLevel(layer_texture, layer_sampler, in.uv, 0.0);
    var alpha = texel.a * composite.params.x;
    let mode = composite.params.y;
    if (mode >= MASK_ALPHA) {
        let mask = textureSampleLevel(mask_texture, layer_sampler, in.mask_uv, 0.0);
        if (mode >= MASK_LUMINANCE) {
            alpha = alpha * dot(mask.rgb, LUMA) * mask.a;
        } else {
            alpha = alpha * mask.a;
        }
    }
    // The transform is stated about the layer's colour, so the coverage comes
    // out of it first and goes back in at the end.
    let straight = texel.rgb / max(texel.a, 0.0001);
    let color = vec3<f32>(
        dot(composite.color_r.rgb, straight) + composite.color_r.a,
        dot(composite.color_g.rgb, straight) + composite.color_g.a,
        dot(composite.color_b.rgb, straight) + composite.color_b.a,
    );
    return vec4<f32>(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)) * alpha, alpha);
}

// A drop shadow: the blurred coverage bound in the mask's place, read `offset`
// back from the pixel and painted in the tint, with what the chain drew before
// the blur laid over it.
//
// The shadow is outside the corner the layer drew into wherever its offset
// reads from beyond that corner, and is read as the nothing that is there.
@fragment
fn fs_shadow(in: VertexOutput) -> @location(0) vec4<f32> {
    if (any(in.uv < composite.uv.xy) || any(in.uv > composite.uv.zw)) {
        return vec4<f32>(0.0);
    }
    let above = textureSampleLevel(layer_texture, layer_sampler, in.uv, 0.0);
    let at = in.uv - composite.blur.xy;
    var cover = 0.0;
    if (all(at >= composite.uv.xy) && all(at <= composite.uv.zw)) {
        cover = textureSampleLevel(mask_texture, layer_sampler, at, 0.0).a;
    }
    let tint = composite.color_r;
    let shadow = vec4<f32>(tint.rgb * tint.a, tint.a) * cover;
    return above + shadow * (1.0 - above.a);
}

// One half of a separable Gaussian.
//
// The pass covers its whole attachment, so there is nothing to project: the
// quad is written in clip space directly and the surface is read straight
// through. What falls outside the corner the layer drew into is the nothing
// that is outside the layer, and is read as such rather than as the nearest
// edge pixel, so a blurred layer fades out instead of streaking.
struct BlurOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_blur(@builtin(vertex_index) vertex_index: u32) -> BlurOutput {
    let corner = quad_corner(vertex_index);
    var out: BlurOutput;
    out.clip_position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = corner;
    return out;
}

@fragment
fn fs_blur(in: BlurOutput) -> @location(0) vec4<f32> {
    let stride = composite.blur.xy;
    let deviation = max(composite.blur.z, 0.0001);
    let taps = i32(composite.blur.w);
    var total = vec4<f32>(0.0);
    var weights = 0.0;
    for (var tap = -taps; tap <= taps; tap = tap + 1) {
        let offset = f32(tap);
        let weight = exp(-0.5 * offset * offset / (deviation * deviation));
        let at = in.uv + stride * offset;
        let inside = all(at >= composite.uv.xy) && all(at <= composite.uv.zw);
        if (inside) {
            total = total + weight * textureSampleLevel(layer_texture, layer_sampler, at, 0.0);
        }
        weights = weights + weight;
    }
    return total / max(weights, 0.0001);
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
