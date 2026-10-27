// Integer carriers keep continuous fields separate from exact metadata.
fn gbuffer_pair8(value: vec2<f32>) -> u32 {
    let bytes = vec2<u32>(round(clamp(value, vec2<f32>(0.0), vec2<f32>(1.0)) * 255.0));
    return bytes.x | (bytes.y << 8u);
}
fn gbuffer_unpair8(value: u32) -> vec2<f32> {
    return vec2<f32>(f32(value & 255u), f32(value >> 8u)) / 255.0;
}
fn gbuffer_pack_albedo(color: vec4<f32>, gi: u32) -> vec4<u32> {
    return vec4<u32>(gbuffer_pair8(color.rg), gbuffer_pair8(color.ba), gi & 65535u, gi >> 16u);
}
fn gbuffer_albedo(value: vec4<u32>) -> vec4<f32> {
    return vec4<f32>(gbuffer_unpair8(value.x), gbuffer_unpair8(value.y));
}
fn gbuffer_gi(value: vec4<u32>) -> u32 { return value.z | (value.w << 16u); }
fn gbuffer_normal(value: vec4<u32>) -> vec3<f32> {
    if value.y == 0u {
        if value.x == 0u { return vec3<f32>(0.0); }
        // The graph's clear vector retains its original half-float magnitude.
        let clear = vec3<f32>(unpack2x16float(value.x).x, unpack2x16float(value.z).x, unpack2x16float(value.w).x);
        if !all(abs(clear) <= vec3<f32>(65504.0)) { return vec3<f32>(0.0); }
        return clear;
    }
    if value.x == 0u { return vec3<f32>(0.0); }
    let oct = (vec2<f32>(value.xy) - vec2<f32>(32768.0)) / 32767.0;
    var n = vec3<f32>(oct, 1.0 - abs(oct.x) - abs(oct.y));
    let fold = max(-n.z, 0.0);
    n.x += select(fold, -fold, n.x >= 0.0);
    n.y += select(fold, -fold, n.y >= 0.0);
    return normalize(n);
}
fn gbuffer_pack_direction(normal: vec3<f32>) -> vec2<u32> {
    let magnitude = dot(normal, normal);
    if !(magnitude > 1e-12 && magnitude < 1e30) { return vec2<u32>(0u); }
    var oct = normal.xy / (abs(normal.x) + abs(normal.y) + abs(normal.z));
    if normal.z < 0.0 {
        oct = (vec2<f32>(1.0) - abs(oct.yx)) * select(vec2<f32>(-1.0), vec2<f32>(1.0), oct >= vec2<f32>(0.0));
    }
    return vec2<u32>(round(clamp(oct, vec2<f32>(-1.0), vec2<f32>(1.0)) * 32767.0 + vec2<f32>(32768.0)));
}
fn gbuffer_pack_normal(normal: vec3<f32>, uv: vec2<f32>) -> vec4<u32> {
    var finite_uv = uv;
    if !all(uv >= vec2<f32>(0.0)) || !all(uv <= vec2<f32>(1.0)) { finite_uv = vec2<f32>(0.0); }
    let packed_uv = pack2x16unorm(finite_uv);
    return vec4<u32>(gbuffer_pack_direction(normal), packed_uv & 65535u, packed_uv >> 16u);
}
fn gbuffer_uv_bits(value: vec4<u32>) -> vec2<u32> {
    return select(value.zw, vec2<u32>(0u), value.y == 0u);
}
fn gbuffer_lightmap_uv(value: vec4<u32>) -> vec2<f32> {
    let bits = gbuffer_uv_bits(value);
    return unpack2x16unorm(bits.x | (bits.y << 16u));
}
fn gbuffer_pack_mr(mr: vec2<f32>, occlusion: f32) -> vec2<u32> {
    return vec2<u32>(gbuffer_pair8(mr), pack2x16float(vec2<f32>(clamp(occlusion, 0.0, 1.0), 0.0)) & 65535u);
}
fn gbuffer_mr(value: vec4<u32>) -> vec3<f32> {
    return vec3<f32>(gbuffer_unpair8(value.x), unpack2x16float(value.y).x);
}
