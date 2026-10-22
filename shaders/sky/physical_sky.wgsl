// sky/physical_sky.wgsl - The physical sky behind the scene: the view's
// sky-view table in each direction, and the disc of each atmosphere light,
// E T / Omega for a light of illuminance E whose disc covers the solid angle
// Omega, seen through the transmittance T of the view ray. It is
// scene-referred cd/m^2 already multiplied by the view's pre-exposure, which
// the table and the lights' illuminance carry. The triangle lies on the far
// plane, so the sky shows only where the scene left the depth clear.

#import "atmosphere.wgsl"
#import "../common/uniforms.wgsl"

@group(1) @binding(0) var<uniform> atmosphere: Atmosphere;
@group(1) @binding(1) var<uniform> view: SkyView;
@group(1) @binding(2) var transmittance_lut: texture_2d<f32>;
@group(1) @binding(3) var sky_view_lut: texture_2d<f32>;
// Linear, and repeating along u, where the sky-view table's longitude
// wraps; the transmittance table is read inside its edge texels.
@group(1) @binding(4) var sky_sampler: sampler;

struct SkyOutput {
    @builtin(position) position: vec4<f32>,
    // The world direction through the pixel. Left unnormalised, it
    // interpolates across the screen exactly.
    @location(0) direction: vec3<f32>,
};

// The world direction through `ndc`, from the projection and the view's
// rotation alone. Unprojecting through `inv_view_proj` loses the direction
// to the camera's position, degrees of it some kilometres up, and to the
// near-degenerate depth rows of the projection: the view-space ray is the
// one direction both screen rows of the projection map to `ndc`, the cross
// product of the two, turned to look down -z as views do.
fn view_ray(ndc: vec2<f32>) -> vec3<f32> {
    let p = transpose(camera.proj);
    let ray = cross(p[0].xyz - ndc.x * p[3].xyz, p[1].xyz - ndc.y * p[3].xyz);
    let rotation = mat3x3<f32>(camera.view[0].xyz, camera.view[1].xyz, camera.view[2].xyz);
    return transpose(rotation) * select(ray, -ray, ray.z > 0.0);
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> SkyOutput {
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    var out: SkyOutput;
    out.position = vec4<f32>(x, y, 1.0, 1.0);
    out.direction = view_ray(vec2<f32>(x, y));
    return out;
}

@fragment
fn fs_main(in: SkyOutput) -> @location(0) vec4<f32> {
    let direction = normalize(in.direction);
    let r = view.radius;
    let uv = atmosphere_sky_view_uv(atmosphere, r, direction);
    var luminance = textureSampleLevel(sky_view_lut, sky_sampler, uv, 0.0).rgb;
    for (var index = 0u; index < 2u; index++) {
        let light = view.lights[index];
        if light.disc_solid_angle > 0.0 && dot(direction, light.direction) >= light.disc_cosine {
            let transmittance = atmosphere_transmittance_to_top(
                atmosphere, transmittance_lut, sky_sampler, r, direction.y);
            luminance += light.illuminance * transmittance / light.disc_solid_angle;
        }
    }
    return vec4<f32>(min(luminance, vec3<f32>(HALF_MAX)), 1.0);
}
