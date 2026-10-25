@group(0) @binding(0) var source: texture_2d_array<f32>;
@group(0) @binding(1) var destination: texture_storage_2d_array<rgba16float, write>;
@group(0) @binding(2) var source_sampler: sampler;
struct CopyOrientation { mirror_x: u32, _pad0: u32, _pad1: u32, _pad2: u32 };
@group(0) @binding(3) var<uniform> orientation: CopyOrientation;

@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(destination);
    if any(id.xy >= size) { return; }
    var uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size);
    if orientation.mirror_x != 0u { uv.x = 1.0 - uv.x; }
    let sampled = textureSampleLevel(source, source_sampler, uv, i32(id.z), 0.0);
    // Bound raw captures before the shared GGX filter accumulates them.
    let finite = select(vec4<f32>(0.0), sampled, sampled == sampled);
    textureStore(destination, vec2<i32>(id.xy), i32(id.z), clamp(finite, vec4<f32>(0.0), vec4<f32>(65504.0)));
}
