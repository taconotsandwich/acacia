// The editor's selection and hover outline: the outlined shapes drawn into a
// mask, then a ring around the mask drawn over the frame.

// The mask: red is the active node, green the rest of the selection, blue the
// hovered node, each the coverage of its shapes. Alpha is set where a shape
// is in front of the scene, and left clear where other geometry hides it.

struct MaskView {
    view_projection: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> mask_view: MaskView;

struct MaskVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) kind: u32,
};

// `position.w` holds the shape's kind: 0 active, 1 selected, 2 hovered.
@vertex
fn vs_mask(@location(0) position: vec4<f32>) -> MaskVertex {
    var out: MaskVertex;
    out.position = mask_view.view_projection * vec4<f32>(position.xyz, 1.0);
    out.kind = u32(position.w + 0.5);
    return out;
}

fn kind_coverage(kind: u32) -> vec3<f32> {
    return vec3<f32>(f32(kind == 0u), f32(kind == 1u), f32(kind == 2u));
}

@fragment
fn fs_mask_visible(in: MaskVertex) -> @location(0) vec4<f32> {
    return vec4<f32>(kind_coverage(in.kind), 1.0);
}

@fragment
fn fs_mask_hidden(in: MaskVertex) -> @location(0) vec4<f32> {
    return vec4<f32>(kind_coverage(in.kind), 0.0);
}

// The ring: each pixel outside the mask takes the color of the nearest kind
// within its width, active first, then selected, then hovered.

struct Outline {
    active_color: vec4<f32>,
    selected_color: vec4<f32>,
    hovered_color: vec4<f32>,
    // x: opacity where the shape is hidden; y: selection width and z: hover
    // width, in target pixels.
    params: vec4<f32>,
    // The output rectangle in target pixels: origin, then size.
    rect: vec4<f32>,
};

@group(0) @binding(1) var<uniform> outline: Outline;
@group(0) @binding(2) var mask: texture_2d<f32>;

@vertex
fn vs_outline(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

fn mask_at(pixel: vec2<f32>) -> vec4<f32> {
    let size = vec2<i32>(textureDimensions(mask));
    let uv = (pixel - outline.rect.xy) / max(outline.rect.zw, vec2<f32>(1.0));
    if (any(uv < vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0))) {
        return vec4<f32>(0.0);
    }
    let texel = clamp(vec2<i32>(floor(uv * vec2<f32>(size))), vec2<i32>(0), size - vec2<i32>(1));
    return textureLoad(mask, texel, 0);
}

@fragment
fn fs_outline(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let here = mask_at(position.xy);
    if (max(here.r, max(here.g, here.b)) >= 0.5) {
        discard;
    }
    let selection_width = outline.params.y;
    let hover_width = outline.params.z;
    let reach = i32(ceil(max(selection_width, hover_width)));
    var active_near = 0.0;
    var selected_near = 0.0;
    var hovered_near = 0.0;
    var selection_shown = 0.0;
    var hover_shown = 0.0;
    for (var dy = -reach; dy <= reach; dy = dy + 1) {
        for (var dx = -reach; dx <= reach; dx = dx + 1) {
            let offset = vec2<f32>(f32(dx), f32(dy));
            let reach_px = length(offset);
            let around = mask_at(position.xy + offset);
            if (reach_px <= selection_width) {
                active_near = max(active_near, around.r);
                selected_near = max(selected_near, around.g);
                if (max(around.r, around.g) >= 0.5) {
                    selection_shown = max(selection_shown, around.a);
                }
            }
            if (reach_px <= hover_width) {
                hovered_near = max(hovered_near, around.b);
                if (around.b >= 0.5) {
                    hover_shown = max(hover_shown, around.a);
                }
            }
        }
    }
    var color = vec4<f32>(0.0);
    var shown = 0.0;
    if (active_near >= 0.5) {
        color = outline.active_color;
        shown = selection_shown;
    } else if (selected_near >= 0.5) {
        color = outline.selected_color;
        shown = selection_shown;
    } else if (hovered_near >= 0.5) {
        color = outline.hovered_color;
        shown = hover_shown;
    } else {
        discard;
    }
    let opacity = select(outline.params.x, 1.0, shown >= 0.5);
    return vec4<f32>(color.rgb, color.a * opacity);
}
