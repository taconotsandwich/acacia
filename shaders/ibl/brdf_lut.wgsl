// ibl/brdf_lut.wgsl
//
// Compute the split-sum approximation BRDF LUT for IBL specular.
//
// Karis (2013) "Real Shading in Unreal Engine 4" split-sum approximation:
//   integral over hemisphere of f_specular * (n.l) dl
//       ~= prefilter(roughness, R) * (F0 * scale + bias)
//
// This shader writes the (scale, bias) pair for every (NdotV, roughness)
// cell into a 2D Rg16Float texture. Tied 1:1 with the prefiltered cubemap
// (computed separately in shaders/ibl/prefilter_env.wgsl) and sampled in
// the deferred lighting pass and SSR fallback.
//
// Sample count of 64 is the documented IBL practice (Karis recommends
// >=32 to avoid visible banding at low roughness; 64 is the safer choice
// while keeping the one-time precompute cost negligible).

#import "sampling.wgsl"

// Storage format is rgba16float (not rg16float) because rg16float is not
// in the WebGPU/wgpu baseline storage format set; the .b and .a channels
// are unused. The deferred lighting / SSR samplers only read .rg.
@group(0) @binding(0)
var brdf_lut: texture_storage_2d<rgba16float, write>;

// Smith's geometry term with Schlick-GGX, the IBL flavor (k = a*a / 2),
// which is the appropriate variant for the split-sum integration.
fn geometry_schlick_ggx_ibl(n_dot_v: f32, roughness: f32) -> f32 {
    let a = roughness;
    let k = (a * a) / 2.0;
    let denom = n_dot_v * (1.0 - k) + k;
    return n_dot_v / max(denom, 1e-6);
}

fn geometry_smith_ibl(n_dot_v: f32, n_dot_l: f32, roughness: f32) -> f32 {
    return geometry_schlick_ggx_ibl(n_dot_v, roughness)
         * geometry_schlick_ggx_ibl(n_dot_l, roughness);
}

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(brdf_lut);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }

    // Map texel center to (NdotV, roughness) in [0, 1] each. Clamp NdotV
    // to a tiny floor so we never divide by zero in the integrand.
    let n_dot_v = max((f32(gid.x) + 0.5) / f32(dims.x), 1e-4);
    let roughness = max((f32(gid.y) + 0.5) / f32(dims.y), 1e-4);

    // View vector chosen in tangent space so N = (0,0,1) is constant.
    let v = vec3<f32>(sqrt(1.0 - n_dot_v * n_dot_v), 0.0, n_dot_v);
    let n = vec3<f32>(0.0, 0.0, 1.0);

    var scale = 0.0;
    var bias = 0.0;

    for (var i = 0u; i < SAMPLE_COUNT; i = i + 1u) {
        let xi = hammersley(i, SAMPLE_COUNT);
        let h = importance_sample_ggx(xi, n, roughness);
        let l = normalize(2.0 * dot(v, h) * h - v);

        let n_dot_l = clamp(l.z, 0.0, 1.0);
        let n_dot_h = clamp(h.z, 0.0, 1.0);
        let v_dot_h = clamp(dot(v, h), 0.0, 1.0);

        if n_dot_l > 0.0 {
            let g = geometry_smith_ibl(n_dot_v, n_dot_l, roughness);
            // Visible-area weighting: pdf(h) cancels D, leaving G*V*H/(N*V*N*H).
            let g_vis = (g * v_dot_h) / max(n_dot_h * n_dot_v, 1e-6);
            let fc = pow(1.0 - v_dot_h, 5.0);
            scale = scale + (1.0 - fc) * g_vis;
            bias = bias + fc * g_vis;
        }
    }

    scale = scale / f32(SAMPLE_COUNT);
    bias = bias / f32(SAMPLE_COUNT);

    textureStore(brdf_lut, vec2<i32>(gid.xy), vec4<f32>(scale, bias, 0.0, 1.0));
}
