// light2d/light2d.wgsl — Fullscreen 2D ambient + directional + point lighting.
//
// Both vs_main and fs_main live here so they can be loaded as a single
// wgpu::ShaderModule, following the convention in `shaders/post/`.
//
// Bindings:
//   group(0) binding(0) — sprite_color texture (sampled)
//   group(0) binding(1) — sprite_color sampler (shared with normal)
//   group(0) binding(2) — sprite_normal texture (sampled)
//   group(0) binding(3) — shadow_map_2d texture (256 × 16, R32Float, sampled via textureLoad)
//   group(1) binding(0) — LightBuffer2D storage buffer (read-only)
//   group(2) binding(0) — LightViewUniform (cam_uniform for world-pos reconstruction)
//
// Types inlined here; must stay in sync with `GpuLight2D` in
// `crates/acacia-light2d/src/light_buffer.rs`.
//
// `sprite_color` holds premultiplied linear light. The pass lights it in
// linear light, and `TARGET_NEEDS_SRGB_ENCODE` encodes the result for a target
// whose format does not encode on store.
//
// Shadow encoding (Phase 5): `light.spot_angles[1]` carries the shadow-map
// row index for point lights — `-1.0` if the light is not shadow-casting,
// otherwise `0.0..15.0`. See `crates/acacia-light2d/src/frame_prep.rs`.

// -- 2D light types --------------------------------------------------------

const LIGHT_2D_TYPE_AMBIENT: f32 = 0.0;
const LIGHT_2D_TYPE_DIRECTIONAL: f32 = 1.0;
const LIGHT_2D_TYPE_POINT: f32 = 2.0;

struct GpuLight2D {
    position_range:  vec4<f32>,
    direction_type:  vec4<f32>,
    color_intensity: vec4<f32>,
    spot_angles:     vec4<f32>,
};

struct LightBuffer2D {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    // As many lights as the frame streams, at least one: `count` of them are
    // live, up to 256.
    lights: array<GpuLight2D>,
};

// -- Bindings --------------------------------------------------------------

@group(0) @binding(0) var sprite_color_texture: texture_2d<f32>;
@group(0) @binding(1) var sprite_color_sampler: sampler;
@group(0) @binding(2) var sprite_normal_texture: texture_2d<f32>;
@group(0) @binding(3) var shadow_map_2d: texture_2d<f32>;

@group(1) @binding(0) var<storage, read> light_buffer: LightBuffer2D;

// Group 2: per-frame camera viewport uniform for world-position reconstruction.
//
// `cam_uniform` = [cam_x, cam_y, half_w, half_h] in world units. The
// fragment shader uses this to convert each fragment's screen-space UV back
// into a world-space position for point-light distance calculations:
//   world_x = cam_x + (uv.x * 2 - 1) * half_w
//   world_y = cam_y + (1 - uv.y * 2) * half_h
struct LightViewUniform {
    cam_uniform: vec4<f32>,
    background: vec4<f32>,
};
@group(2) @binding(0) var<uniform> view_2d: LightViewUniform;

// -- Vertex stage ----------------------------------------------------------

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, (1.0 - y) * 0.5);
    return out;
}

// -- Fragment stage --------------------------------------------------------

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let cutoff = vec3<f32>(0.0031308);
    let srgb_lo = c * 12.92;
    let srgb_hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(srgb_hi, srgb_lo, c <= cutoff);
}

// `color`, premultiplied linear light, as the target stores it. A target that
// does not encode on store gets the encoded colour, premultiplied again so the
// blend still lays it over what the target holds.
fn target_color(color: vec4<f32>) -> vec4<f32> {
#ifdef TARGET_NEEDS_SRGB_ENCODE
    if (color.a <= 0.0) {
        return vec4<f32>(linear_to_srgb(color.rgb), color.a);
    }
    return vec4<f32>(linear_to_srgb(color.rgb / color.a) * color.a, color.a);
#else
    return color;
#endif
}

// Camera clears store straight RGB, including when their alpha is below
// one. Compose the premultiplied sprites over that clear in the target's
// blend space, matching attachment clear followed by sprite blending.
fn over_background(color: vec4<f32>) -> vec4<f32> {
    var background = view_2d.background;
#ifdef TARGET_NEEDS_SRGB_ENCODE
    background = vec4<f32>(linear_to_srgb(background.rgb), background.a);
#endif
    return target_color(color) + background * (1.0 - color.a);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let sprite = textureSample(sprite_color_texture, sprite_color_sampler, in.uv);
    let count = light_buffer.count;
    if (count == 0u || sprite.a <= 0.0) {
        return over_background(sprite);
    }

    // sprite_normal is `Rgba16Float`: the sprite shader writes the normalized
    // view-space normal directly. Re-normalize to absorb any minor precision
    // loss across the attachment + sampler.
    let normal_sample = textureSample(sprite_normal_texture, sprite_color_sampler, in.uv);
    let view_normal = normalize(normal_sample.xyz);

    var lit = vec3<f32>(0.0, 0.0, 0.0);

    for (var i: u32 = 0u; i < count; i++) {
        let light = light_buffer.lights[i];
        let light_type = light.direction_type.w;
        let color = light.color_intensity.xyz;
        let intensity = light.color_intensity.w;

        if light_type == LIGHT_2D_TYPE_AMBIENT {
            // Ambient: uniform additive tint over the sprite color.
            lit += sprite.rgb * color * intensity;
        } else if light_type == LIGHT_2D_TYPE_DIRECTIONAL {
            // Directional: dot product with per-pixel view-space normal. The
            // light's `direction_type.xy` is the direction the light travels;
            // surface lit normal points *toward* the source, so flip the
            // sign. Lift to 3D with z = 1 (light comes "from above" the 2D
            // plane, toward the viewer) so a flat sprite normal (0, 0, 1)
            // still receives directional contribution and normal-mapped
            // sprites get a meaningful directional gradient.
            let light_dir_3d = normalize(vec3<f32>(-light.direction_type.x,
                                                  -light.direction_type.y,
                                                  1.0));
            let n_dot_l = max(dot(view_normal, light_dir_3d), 0.0);
            lit += sprite.rgb * color * intensity * n_dot_l;
        } else if light_type == LIGHT_2D_TYPE_POINT {
            let light_pos = light.position_range.xy;
            let radius    = light.position_range.w;
            let falloff   = light.spot_angles.x;
            let slot_idx_f = light.spot_angles.y;

            // Reconstruct world position from screen UV using cam_uniform.
            let world_x = view_2d.cam_uniform.x + (in.uv.x * 2.0 - 1.0) * view_2d.cam_uniform.z;
            let world_y = view_2d.cam_uniform.y + (1.0 - in.uv.y * 2.0) * view_2d.cam_uniform.w;
            let frag_world = vec2<f32>(world_x, world_y);

            let to_light_vec = light_pos - frag_world;
            let dist = length(to_light_vec);

            if (dist < radius) {
                var in_shadow = false;
                if (slot_idx_f >= 0.0) {
                    // Fragment's angle relative to the light. `atan2` returns
                    // [-π, π]; remap to [0, 2π) and snap to the matching
                    // shadow-map texel.
                    let frag_dir = frag_world - light_pos;
                    var angle = atan2(frag_dir.y, frag_dir.x);
                    if (angle < 0.0) {
                        angle = angle + 6.28318530718;
                    }
                    let angle_idx = u32(angle / 6.28318530718 * 256.0) % 256u;
                    let slot_idx = i32(slot_idx_f);
                    let shadow_dist = textureLoad(
                        shadow_map_2d,
                        vec2<i32>(i32(angle_idx), slot_idx),
                        0,
                    ).r;
                    // A small bias avoids self-shadowing at the occluder edge.
                    if (shadow_dist > 0.0 && dist > shadow_dist + 0.001) {
                        in_shadow = true;
                    }
                }

                if (!in_shadow) {
                    let t   = clamp(1.0 - dist / radius, 0.0, 1.0);
                    let att = pow(t, max(falloff, 0.0001));  // avoid 0^0 in case of authoring mistake

                    // Lift to 3D with z=1 — same convention as directional lights.
                    let l_dir_3d = normalize(vec3<f32>(to_light_vec, 1.0));
                    let n_dot_l  = max(dot(view_normal, l_dir_3d), 0.0);

                    lit += sprite.rgb * color * intensity * att * n_dot_l;
                }
            }
        }
    }

    return over_background(vec4<f32>(lit, sprite.a));
}
