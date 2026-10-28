#import "../common/gbuffer_codec.wgsl"
@group(0) @binding(0) var depth: texture_depth_multisampled_2d;
@group(0) @binding(1) var source: texture_multisampled_2d<u32>;
#ifdef NORMAL_FLOAT
@group(0) @binding(2) var normal_source: texture_multisampled_2d<f32>;
#endif
@vertex fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(index & 1u) * 4 - 1), f32(i32(index & 2u) * 2 - 1), 0.0, 1.0);
}
@fragment fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let pixel = vec2<i32>(position.xy);
    var nearest = textureLoad(depth, pixel, 0u);
    var selected = 0u;
    let count = textureNumSamples(depth);
    for (var i = 1u; i < count; i++) {
        let candidate = textureLoad(depth, pixel, i);
        if candidate < nearest { nearest = candidate; selected = i; }
    }
    let exact = textureLoad(source, pixel, selected);
#ifdef ALBEDO
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < count; i++) { sum += gbuffer_albedo(textureLoad(source, pixel, i)); }
    return gbuffer_pack_albedo(sum / f32(count), gbuffer_gi(exact));
#else
#ifdef METALLIC_ROUGHNESS
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < count; i++) { sum += gbuffer_mr(textureLoad(source, pixel, i)); }
    let average = sum / f32(count);
    return vec4<u32>(gbuffer_pack_mr(average.xy, average.z), 0u, 0u);
#else
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < count; i++) {
#ifdef NORMAL_FLOAT
        let n = textureLoad(normal_source, pixel, i).xyz;
        let magnitude = dot(n, n);
        if magnitude > 1e-12 && magnitude < 1e30 { sum += n; }
#else
        sum += gbuffer_normal(textureLoad(source, pixel, i));
#endif
    }
    return vec4<u32>(gbuffer_pack_direction(sum), gbuffer_uv_bits(exact));
#endif
#endif
}
