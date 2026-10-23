#import "../fullscreen.wgsl"
#import "../public/render/camera.wgsl"
#import "../common/aerial.wgsl"
#import "../common/froxel.wgsl"

@group(0) @binding(0) var<uniform> camera: AcaciaCameraUniforms;
@group(0) @binding(1) var scene_depth: texture_depth_2d;
#ifdef ATMOSPHERE
@group(0) @binding(2) var luminance: texture_3d<f32>;
@group(0) @binding(3) var transmission: texture_3d<f32>;
#endif
@group(0) @binding(4) var volume_sampler: sampler;
#ifdef FOG
@group(0) @binding(5) var fog_volume: texture_3d<f32>;
#endif

fn transport(in: FullscreenOutput) -> AerialTransport {
    let size = vec2<f32>(textureDimensions(scene_depth));
    let pixel = vec2<i32>(clamp(in.uv * size, vec2<f32>(0.0), size - 1.0));
    let depth = textureLoad(scene_depth, pixel, 0);
    var view_depth = camera.far;
    var result = AerialTransport(vec3<f32>(0.0), vec3<f32>(1.0));
    if depth < 1.0 {
        let world_h = camera.inv_view_proj * vec4<f32>(uv_to_ndc(in.uv), depth, 1.0);
        let view = camera.view * vec4<f32>(world_h.xyz / world_h.w, 1.0);
        view_depth = -view.z;
#ifdef ATMOSPHERE
        result = sample_aerial(luminance, transmission, volume_sampler, in.uv, view_depth, camera.far);
#endif
    }
#ifdef FOG
    let fog = sample_fog(fog_volume, volume_sampler, in.uv, view_depth, camera.near, camera.far);
    result = AerialTransport(fog.rgb + fog.a * result.luminance, fog.a * result.transmittance);
#else
    if depth >= 1.0 { discard; }
#endif
    return result;
}

// RGB multiply followed by additive pre-exposed light preserves alpha.
@fragment fn fs_transmittance(in: FullscreenOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(transport(in).transmittance, 1.0);
}
@fragment fn fs_luminance(in: FullscreenOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(transport(in).luminance, 0.0);
}

#ifdef FOG
// Uncovered MSAA samples see the entire fog column, even when the closest
// resolved depth belongs to a foreground surface in the same pixel.
@fragment fn fs_sky_transmittance(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let fog = sample_fog(fog_volume, volume_sampler, in.uv, camera.far, camera.near, camera.far);
    return vec4<f32>(vec3<f32>(fog.a), 1.0);
}
@fragment fn fs_sky_luminance(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let fog = sample_fog(fog_volume, volume_sampler, in.uv, camera.far, camera.near, camera.far);
    return vec4<f32>(fog.rgb, 0.0);
}
#endif
