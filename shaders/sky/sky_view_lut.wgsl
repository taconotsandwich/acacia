// sky/sky_view_lut.wgsl - The luminance of the sky in every direction from
// the view, lit by the scene's atmosphere lights (Hillaire 2020). It is
// scene-referred cd/m^2 already multiplied by the view's pre-exposure, which
// the lights' illuminance carries. The ground is not drawn: rays that meet
// it stop there.

#import "sky_luminance.wgsl"
#import "../fullscreen.wgsl"

@group(0) @binding(0) var<uniform> atmosphere: Atmosphere;
@group(0) @binding(1) var<uniform> view: SkyView;
@group(0) @binding(2) var transmittance_lut: texture_2d<f32>;
@group(0) @binding(3) var multiscattering_lut: texture_2d<f32>;
@group(0) @binding(4) var lut_sampler: sampler;

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let direction = atmosphere_sky_view_direction(atmosphere, view.radius, in.position.xy);
    let luminance = atmosphere_sky_luminance(
        atmosphere, view, transmittance_lut, multiscattering_lut, lut_sampler, direction);
    return vec4<f32>(min(luminance, vec3<f32>(HALF_MAX)), 1.0);
}
