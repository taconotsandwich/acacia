// post/volumetric_scatter.wgsl - Scatter light contributions into froxel grid
#import "../common/constants.wgsl"
#import "../common/froxel.wgsl"

struct VolumetricParams {
    froxel: FroxelParams,
    density: f32,
    scattering: f32,
    absorption: f32,
    _pad: f32,
};

// Light data (same layout as deferred lighting pass)
struct GpuLight {
    position_range:  vec4<f32>,
    direction_type:  vec4<f32>,
    color_intensity: vec4<f32>,
    spot_angles:     vec4<f32>,
};

struct LightBuffer {
    count: u32,
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
    lights: array<GpuLight, 256>,
};

@group(0) @binding(0) var<uniform> params: VolumetricParams;
@group(0) @binding(1) var<storage, read> light_buffer: LightBuffer;
@group(0) @binding(2) var<storage, read_write> froxel_grid: array<vec4<f32>>;

// Henyey-Greenstein phase function
fn henyey_greenstein(cos_theta: f32, g: f32) -> f32 {
    let g2 = g * g;
    let denom = 1.0 + g2 - 2.0 * g * cos_theta;
    return (1.0 - g2) / (4.0 * PI * pow(denom, 1.5));
}

@compute @workgroup_size(4, 4, 4)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let grid_size = params.froxel.grid_size;
    if gid.x >= grid_size.x || gid.y >= grid_size.y || gid.z >= grid_size.z {
        return;
    }

    let world_pos = froxel_to_world(gid, params.froxel);
    let idx = froxel_linear_index(gid, grid_size);

    var inscatter = vec3<f32>(0.0);
    let extinction = params.absorption + params.scattering;

    // Accumulate light contributions
    for (var i = 0u; i < light_buffer.count; i = i + 1u) {
        let light = light_buffer.lights[i];
        let light_type = light.direction_type.w;
        let light_color = light.color_intensity.xyz * light.color_intensity.w;

        var light_dir: vec3<f32>;
        var attenuation: f32 = 1.0;

        if light_type < 0.5 {
            // Directional light
            light_dir = normalize(-light.direction_type.xyz);
        } else {
            // Point/Spot light
            let to_light = light.position_range.xyz - world_pos;
            let dist = length(to_light);
            light_dir = to_light / max(dist, 0.001);
            let range = light.position_range.w;
            if range > 0.0 {
                let ratio = dist / range;
                let ratio2 = ratio * ratio;
                let ratio4 = ratio2 * ratio2;
                let falloff = clamp(1.0 - ratio4, 0.0, 1.0);
                attenuation = (falloff * falloff) / max(dist * dist, 0.001);
            }
        }

        // Simple isotropic phase function (g=0 for uniform fog)
        let phase = henyey_greenstein(0.0, 0.0); // 1/(4*PI) for isotropic

        inscatter += light_color * attenuation * phase * params.scattering * params.density;
    }

    // Store inscattered light and extinction
    froxel_grid[idx] = vec4<f32>(inscatter, extinction * params.density);
}
