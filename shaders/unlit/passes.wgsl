// unlit/passes.wgsl - Shared forward unlit pass
#import "../common/uniforms.wgsl"
#import "../common/vertex.wgsl"

// Surface provider contract: sample_unlit_surface(VertexOutput) -> vec4<f32>;
// material_alpha_cutoff(VertexOutput) -> f32. Colour includes vertex colour
// and texture sampling, before alpha cutoff and vertex media.

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = sample_unlit_surface(in);
    let cutoff = material_alpha_cutoff(in);
    if (cutoff > 0.0) {
        if (color.a < cutoff) {
            discard;
        }
    }
    // Unlit colour is display-referred, written as authored.
    return apply_vertex_media(in, color);
}
