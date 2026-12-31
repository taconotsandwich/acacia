fn bayer4x4_centered(cell: vec2<i32>) -> f32 {
    let x = u32(cell.x) & 3u;
    let y = u32(cell.y) & 3u;
    var bayer = array<f32, 16>(
         0.0,  8.0,  2.0, 10.0,
        12.0,  4.0, 14.0,  6.0,
         3.0, 11.0,  1.0,  9.0,
        15.0,  7.0, 13.0,  5.0,
    );
    return (bayer[y * 4u + x] + 0.5) / 16.0 - 0.5;
}

const SHADOW_2D_ANGLE_SAMPLES: f32 = 256.0;
const SHADOW_2D_TAU: f32 = 6.28318530718;
const SHADOW_2D_MAX_SOFT_BINS: f32 = 6.0;

fn sample_point_shadow_2d(
    slot_idx: i32,
    frag_dir: vec2<f32>,
    dist: f32,
    softness: f32,
) -> f32 {
    // Fragment's angle relative to the light. `atan2` returns [-pi, pi];
    // remap to [0, 2pi) and map into the 256-sample polar shadow map.
    var angle = atan2(frag_dir.y, frag_dir.x);
    if (angle < 0.0) {
        angle = angle + SHADOW_2D_TAU;
    }
    let angle_pos = angle / SHADOW_2D_TAU * SHADOW_2D_ANGLE_SAMPLES;
    if (softness <= 1e-4) {
        let angle_idx = u32(angle_pos) % 256u;
        let shadow_dist = textureLoad(
            shadow_map_2d,
            vec2<i32>(i32(angle_idx), slot_idx),
            0,
        ).r;
        // A small bias avoids self-shadowing at the occluder edge.
        return select(1.0, 0.0, shadow_dist > 0.0 && dist > shadow_dist + 0.001);
    }

    let half_span = softness * SHADOW_2D_MAX_SOFT_BINS;
    let lo = angle_pos - half_span;
    let hi = angle_pos + half_span;
    let base = i32(floor(angle_pos));
    let half_k = i32(ceil(half_span));
    var vis_sum = 0.0;
    var weight_sum = 0.0;
    for (var k: i32 = -half_k; k <= half_k; k++) {
        let cell_lo = f32(base + k);
        let cell_hi = cell_lo + 1.0;
        let overlap = max(min(cell_hi, hi) - max(cell_lo, lo), 0.0);
        if (overlap > 0.0) {
            let angle_idx = (base + k + 256) % 256;
            let shadow_dist = textureLoad(
                shadow_map_2d,
                vec2<i32>(angle_idx, slot_idx),
                0,
            ).r;
            let unoccluded = select(1.0, 0.0, shadow_dist > 0.0 && dist > shadow_dist + 0.001);
            vis_sum += unoccluded * overlap;
            weight_sum += overlap;
        }
    }
    return select(1.0, vis_sum / weight_sum, weight_sum > 0.0);
}

// The light's cookie at `frag_world`, colour times alpha. The cookie spans
// the light's radius square, its right edge along the light's +X and its top
// edge along the light's +Y. The includer binds `cookie_atlas_2d` and
// `cookie_sampler_2d`.
fn sample_cookie_2d(light: GpuLight2D, frag_world: vec2<f32>) -> vec3<f32> {
    let delta = frag_world - light.position_range.xy;
    let axis = light.cookie_axis.xy;
    let uv = clamp(
        vec2<f32>(0.5 + dot(delta, axis), 0.5 + dot(delta, vec2<f32>(axis.y, -axis.x))),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let rect = light.cookie_uv_rect;
    let texel = textureSampleLevel(cookie_atlas_2d, cookie_sampler_2d, rect.xy + uv * rect.zw, 0.0);
    return texel.rgb * texel.a;
}

fn light_affects_sort_layer(light: GpuLight2D, sort_layer: u32) -> bool {
    let word = (sort_layer >> 5u) & 7u;
    let bit = 1u << (sort_layer & 31u);
    let lane = word & 3u;
    let mask = select(light.target_layers_lo[lane], light.target_layers_hi[lane], word >= 4u);
    return (mask & bit) != 0u;
}

fn evaluate_light_2d(
    surface_color: vec3<f32>,
    view_normal: vec3<f32>,
    frag_world: vec2<f32>,
    dither_cell: vec2<i32>,
    surface_sort_layer: u32,
) -> vec3<f32> {
    if (light_buffer.count == 0u) {
        return surface_color;
    }
    var lit = vec3<f32>(0.0, 0.0, 0.0);

    for (var i: u32 = 0u; i < light_buffer.count; i++) {
        let light = light_buffer.lights[i];
        if (!light_affects_sort_layer(light, surface_sort_layer)) {
            continue;
        }
        let light_type = light.direction_type.w;
        let color = light.color_intensity.xyz;
        let intensity = light.color_intensity.w;

        if light_type == LIGHT_2D_TYPE_AMBIENT {
            // Ambient: uniform additive tint over the sprite color.
            lit += surface_color * color * intensity;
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
            lit += surface_color * color * intensity * n_dot_l;
        } else if (light_type == LIGHT_2D_TYPE_POINT || light_type == LIGHT_2D_TYPE_SPOT) {
            let light_pos = light.position_range.xy;
            let radius    = light.position_range.w;
            let falloff   = light.spot_angles.x;
            let slot_idx_f = light.spot_angles.y;

            let to_light_vec = light_pos - frag_world;
            let dist = length(to_light_vec);

            if (dist < radius) {
                var cone = 1.0;
                if (light_type == LIGHT_2D_TYPE_SPOT && dist > 1e-5) {
                    let from_light_dir = (frag_world - light_pos) / dist;
                    let cos_angle = clamp(dot(from_light_dir, light.direction_type.xy), -1.0, 1.0);
                    let cos_inner = light.shadow_cone.z;
                    let cos_outer = light.shadow_cone.w;
                    if (cos_inner <= cos_outer + 1e-6) {
                        cone = select(0.0, 1.0, cos_angle >= cos_outer);
                    } else {
                        cone = clamp((cos_angle - cos_outer) / (cos_inner - cos_outer), 0.0, 1.0);
                    }
                }

                if (cone > 0.0) {
                    let shadow_strength = clamp(light.shadow_cone.x, 0.0, 1.0);
                    let shadow_softness = clamp(light.shadow_cone.y, 0.0, 1.0);
                    var visibility = 1.0;
                    if (slot_idx_f >= 0.0 && shadow_strength > 0.0 && dist > 0.001) {
                        let raw_visibility = sample_point_shadow_2d(
                            i32(slot_idx_f),
                            frag_world - light_pos,
                            dist,
                            shadow_softness,
                        );
                        visibility = mix(1.0, raw_visibility, shadow_strength);
                    }

                    if (visibility > 0.0) {
                        let t = clamp(1.0 - dist / radius, 0.0, 1.0);
                        // Avoid 0^0 on authoring mistakes; apply cone before band quantization.
                        var att = pow(t, max(falloff, 0.0001)) * cone;
                        let bands = light.spot_angles.z;
                        if (bands >= 1.0) {
                            let dither = clamp(light.spot_angles.w, 0.0, 1.0);
                            let offset = select(0.0, dither * bayer4x4_centered(dither_cell), dither > 0.0);
                            att = clamp(floor(att * bands + 0.5 + offset) / bands, 0.0, 1.0);
                        }

                        // Lift to 3D with z=1 — same convention as directional lights.
                        let l_dir_3d = normalize(vec3<f32>(to_light_vec, 1.0));
                        let n_dot_l = max(dot(view_normal, l_dir_3d), 0.0);

                        // The cookie scales the light's colour after the bands,
                        // so it never moves a band edge.
                        var light_color = color;
                        if (light.cookie_uv_rect.z > 0.0) {
                            light_color = color * sample_cookie_2d(light, frag_world);
                        }

                        lit += surface_color * light_color * intensity * att * n_dot_l * visibility;
                    }
                }
            }
        }
    }

    return lit;
}
