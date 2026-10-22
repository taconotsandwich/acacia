struct ViewUniform {
    view_projection: mat4x4<f32>,
};

struct ShapeUniform {
    model: mat4x4<f32>,
    tint: vec4<f32>,
    params: vec4<f32>,
    material: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var<uniform> shape: ShapeUniform;
@group(2) @binding(0) var color_texture: texture_2d<f32>;
@group(2) @binding(1) var color_sampler: sampler;
#ifdef LIT
@group(3) @binding(0) var normal_texture: texture_2d<f32>;
@group(3) @binding(1) var normal_sampler: sampler;
#endif

struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) tangent: vec2<f32>,
    @location(3) bitangent: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tangent: vec2<f32>,
    @location(2) bitangent: vec2<f32>,
    @location(3) normal_z: f32,
};

fn safe_direction(direction: vec2<f32>, fallback: vec2<f32>) -> vec2<f32> {
    let squared = dot(direction, direction);
    if squared <= 0.00000001 {
        return fallback;
    }
    return direction * inverseSqrt(squared);
}

fn srgb_to_linear(color: vec3<f32>) -> vec3<f32> {
    let low = color / 12.92;
    let high = pow((color + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, color <= vec3<f32>(0.04045));
}

fn linear_to_srgb(color: vec3<f32>) -> vec3<f32> {
    let low = color * 12.92;
    let high = 1.055 * pow(max(color, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, color <= vec3<f32>(0.0031308));
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    let world = shape.model * vec4<f32>(input.position, 0.0, 1.0);
    let fill = shape.params.z > 0.5;
    let world_space_fill = fill && shape.params.y > 0.5;
    var texels = input.uv;
    if world_space_fill {
        texels = world.xy * shape.params.x;
    }
    let tangent = select(input.tangent, vec2<f32>(1.0, 0.0), fill);
    let bitangent = select(input.bitangent, vec2<f32>(0.0, 1.0), fill);
    var output: VertexOutput;
    output.clip_position = view.view_projection * world;
    output.uv = texels;
    output.tangent = safe_direction(
        (shape.model * vec4<f32>(tangent, 0.0, 0.0)).xy,
        vec2<f32>(1.0, 0.0),
    );
    output.bitangent = safe_direction(
        (shape.model * vec4<f32>(bitangent, 0.0, 0.0)).xy,
        vec2<f32>(0.0, 1.0),
    );
    let determinant = shape.model[0].x * shape.model[1].y - shape.model[0].y * shape.model[1].x;
    output.normal_z = select(-1.0, 1.0, determinant >= 0.0);
    if world_space_fill {
        output.tangent = vec2<f32>(1.0, 0.0);
        output.bitangent = vec2<f32>(0.0, 1.0);
        output.normal_z = 1.0;
    }
    return output;
}

#ifdef LIT
struct FragmentOutput {
    @location(0) color: vec4<f32>,
    @location(1) normal: vec4<f32>,
};
#endif

#ifdef LIT
@fragment
fn fs_main(input: VertexOutput) -> FragmentOutput {
#else
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
#endif
    let uv = input.uv / max(vec2<f32>(textureDimensions(color_texture, 0)), vec2<f32>(1.0));
    let sampled = textureSample(color_texture, color_sampler, uv);
    let alpha = sampled.a * shape.tint.a;
    var color = sampled.rgb * srgb_to_linear(shape.tint.rgb);
#ifdef TARGET_NEEDS_SRGB_ENCODE
    color = linear_to_srgb(color);
#endif
    if shape.material.x > 0.5 {
        color *= shape.tint.a;
    } else {
        color *= alpha;
    }
    let result = vec4<f32>(color, alpha);
#ifdef LIT
    let tangent_normal = textureSample(normal_texture, normal_sampler, uv).rgb * 2.0 - 1.0;
    let tangent = safe_direction(input.tangent, vec2<f32>(1.0, 0.0));
    let bitangent = safe_direction(input.bitangent, vec2<f32>(0.0, 1.0));
    let mapped = vec3<f32>(tangent * tangent_normal.x + bitangent * tangent_normal.y,
        tangent_normal.z * input.normal_z);
    let squared = dot(mapped, mapped);
    var normal = vec3<f32>(0.0, 0.0, 1.0);
    if squared > 0.00000001 {
        normal = mapped * inverseSqrt(squared);
    }
    var output: FragmentOutput;
    output.color = result;
    output.normal = vec4<f32>(normal, alpha);
    return output;
#else
    return result;
#endif
}
