// decal/decal.wgsl - Deferred projected decal shader
#import "../common/uniforms.wgsl"
#import "../common/screen_uv.wgsl"

struct DecalUniforms {
    world_to_decal: mat4x4<f32>,
    decal_to_world: mat4x4<f32>,
    base_color: vec4<f32>,
    projection_normal: vec4<f32>,
    material: vec4<f32>,
};

@group(1) @binding(0) var depth_tex: texture_2d<f32>;
@group(2) @binding(0) var<uniform> decal: DecalUniforms;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
};

struct DecalOutput {
    @location(0) albedo: vec4<f32>,
    @location(1) normal: vec4<f32>,
    // .rg carry metallic/roughness; .a carries decal coverage so the
    // Rg8Unorm target's ALPHA_BLENDING uses opacity as SrcAlpha. write_mask
    // GREEN keeps metallic untouched, but the blend math still reads .a.
    @location(2) metallic_roughness: vec4<f32>,
    @location(3) normal_hit: u32,
};

fn cube_position(index: u32) -> vec3<f32> {
    let vertices = array<vec3<f32>, 36>(
        vec3<f32>(-0.5, -0.5,  0.5), vec3<f32>( 0.5, -0.5,  0.5), vec3<f32>( 0.5,  0.5,  0.5),
        vec3<f32>(-0.5, -0.5,  0.5), vec3<f32>( 0.5,  0.5,  0.5), vec3<f32>(-0.5,  0.5,  0.5),

        vec3<f32>( 0.5, -0.5, -0.5), vec3<f32>(-0.5, -0.5, -0.5), vec3<f32>(-0.5,  0.5, -0.5),
        vec3<f32>( 0.5, -0.5, -0.5), vec3<f32>(-0.5,  0.5, -0.5), vec3<f32>( 0.5,  0.5, -0.5),

        vec3<f32>(-0.5, -0.5, -0.5), vec3<f32>(-0.5, -0.5,  0.5), vec3<f32>(-0.5,  0.5,  0.5),
        vec3<f32>(-0.5, -0.5, -0.5), vec3<f32>(-0.5,  0.5,  0.5), vec3<f32>(-0.5,  0.5, -0.5),

        vec3<f32>( 0.5, -0.5,  0.5), vec3<f32>( 0.5, -0.5, -0.5), vec3<f32>( 0.5,  0.5, -0.5),
        vec3<f32>( 0.5, -0.5,  0.5), vec3<f32>( 0.5,  0.5, -0.5), vec3<f32>( 0.5,  0.5,  0.5),

        vec3<f32>(-0.5,  0.5,  0.5), vec3<f32>( 0.5,  0.5,  0.5), vec3<f32>( 0.5,  0.5, -0.5),
        vec3<f32>(-0.5,  0.5,  0.5), vec3<f32>( 0.5,  0.5, -0.5), vec3<f32>(-0.5,  0.5, -0.5),

        vec3<f32>(-0.5, -0.5, -0.5), vec3<f32>( 0.5, -0.5, -0.5), vec3<f32>( 0.5, -0.5,  0.5),
        vec3<f32>(-0.5, -0.5, -0.5), vec3<f32>( 0.5, -0.5,  0.5), vec3<f32>(-0.5, -0.5,  0.5),
    );
    return vertices[index];
}

fn reconstruct_world_position(pixel: vec2<f32>, depth: f32, dims: vec2<u32>) -> vec3<f32> {
    let uv = pixel / vec2<f32>(f32(dims.x), f32(dims.y));
    let ndc = vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    let world = camera.inv_view_proj * ndc;
    return world.xyz / world.w;
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let local_pos = cube_position(vertex_index);
    let world_pos = decal.decal_to_world * vec4<f32>(local_pos, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> DecalOutput {
    let dims = textureDimensions(depth_tex);
    let dims_i = vec2<i32>(i32(dims.x), i32(dims.y));
    let pixel = clamp(
        vec2<i32>(i32(in.clip_position.x), i32(in.clip_position.y)),
        vec2<i32>(0),
        dims_i - vec2<i32>(1),
    );
    let depth = textureLoad(depth_tex, pixel, 0).r;
    let world_pos = reconstruct_world_position(in.clip_position.xy, depth, dims);
    let decal_pos = (decal.world_to_decal * vec4<f32>(world_pos, 1.0)).xyz;

    if any(abs(decal_pos) > vec3<f32>(0.5)) {
        discard;
    }

    let opacity = decal.base_color.a;
    if opacity <= 0.0 || opacity < decal.material.z {
        discard;
    }

    var out: DecalOutput;
    out.albedo = decal.base_color;
    out.normal = vec4<f32>(normalize(decal.projection_normal.xyz), opacity);
    out.metallic_roughness = vec4<f32>(decal.material.x, decal.material.y, 0.0, opacity);
    out.normal_hit = 1u;
    return out;
}
