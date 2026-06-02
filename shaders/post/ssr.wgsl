// post/ssr.wgsl - Screen-Space Reflections via hierarchical ray marching

struct SsrParams {
    proj: mat4x4<f32>,
    inv_proj: mat4x4<f32>,
    viewport_size: vec2<f32>,
    max_steps: u32,
    thickness: f32,
    max_distance: f32,
    _padding: vec3<f32>,
};

@group(0) @binding(0) var depth_tex: texture_2d<f32>;
@group(0) @binding(1) var normal_tex: texture_2d<f32>;
@group(0) @binding(2) var mr_tex: texture_2d<f32>;
@group(0) @binding(3) var hdr_tex: texture_2d<f32>;
@group(0) @binding(4) var output_tex: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var<uniform> params: SsrParams;

fn reconstruct_view_pos(uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv * 2.0 - 1.0, depth, 1.0);
    let view = params.inv_proj * ndc;
    return view.xyz / view.w;
}

fn project_to_uv(view_pos: vec3<f32>) -> vec3<f32> {
    let clip = params.proj * vec4<f32>(view_pos, 1.0);
    let ndc = clip.xyz / clip.w;
    return vec3<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5, ndc.z);
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(output_tex);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }

    let coord = vec2<i32>(gid.xy);
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);

    let depth = textureLoad(depth_tex, coord, 0).r;

    // Skip sky pixels
    if depth >= 1.0 || depth <= 0.0 {
        textureStore(output_tex, coord, vec4<f32>(0.0));
        return;
    }

    // Only reflect for somewhat reflective surfaces
    let mr = textureLoad(mr_tex, coord, 0).rg;
    let roughness = mr.g;
    if roughness > 0.5 {
        textureStore(output_tex, coord, vec4<f32>(0.0));
        return;
    }

    let view_pos = reconstruct_view_pos(uv, depth);
    let normal = normalize(textureLoad(normal_tex, coord, 0).xyz);

    // Reflect view direction
    let view_dir = normalize(view_pos);
    let reflect_dir = reflect(view_dir, normal);

    // Ray march in view space
    let ray_start = view_pos;
    let step_size = params.max_distance / f32(params.max_steps);

    var hit = false;
    var hit_uv = vec2<f32>(0.0);
    var hit_color = vec3<f32>(0.0);

    for (var i = 1u; i <= params.max_steps; i = i + 1u) {
        let ray_pos = ray_start + reflect_dir * step_size * f32(i);
        let projected = project_to_uv(ray_pos);

        // Check if ray went behind camera or out of screen
        if projected.x < 0.0 || projected.x > 1.0 || projected.y < 0.0 || projected.y > 1.0 {
            break;
        }

        let sample_coord = vec2<i32>(projected.xy * vec2<f32>(dims));
        if sample_coord.x < 0 || sample_coord.y < 0 ||
           sample_coord.x >= i32(dims.x) || sample_coord.y >= i32(dims.y) {
            break;
        }

        let scene_depth = textureLoad(depth_tex, sample_coord, 0).r;
        let scene_view = reconstruct_view_pos(projected.xy, scene_depth);

        let depth_diff = ray_pos.z - scene_view.z;

        if depth_diff > 0.0 && depth_diff < params.thickness {
            hit = true;
            hit_uv = projected.xy;
            hit_color = textureLoad(hdr_tex, sample_coord, 0).rgb;
            break;
        }
    }

    if hit {
        // Edge and roughness fades are bounded [0,1] weights, precision-safe in
        // half precision; compute them in `hf` (identity under the f32 prelude).
        // The ray-march positions, projection, and hit test above stay f32 --
        // they select which texels are sampled and must not shift. `hit_color`
        // is HDR reflected scene colour and stays f32 through the final scale.
        let edge_fade = hf(1.0) - hf(smoothstep(0.8, 1.0, max(
            abs(hit_uv.x * 2.0 - 1.0),
            abs(hit_uv.y * 2.0 - 1.0)
        )));
        // Fade based on roughness
        let roughness_fade = hf(1.0) - hf(roughness) * hf(2.0);
        let fade = edge_fade * clamp(roughness_fade, hf(0.0), hf(1.0));

        textureStore(output_tex, coord, vec4<f32>(hit_color * f32(fade), f32(fade)));
    } else {
        textureStore(output_tex, coord, vec4<f32>(0.0));
    }
}
