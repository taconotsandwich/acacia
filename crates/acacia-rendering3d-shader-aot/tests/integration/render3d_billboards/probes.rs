use super::ShaderVariantSet;

pub(super) const COMMON_VERTEX_PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "billboard_common_vertex_probe",
    root_path: "shaders/tests/billboard_common_vertex_probe.wgsl",
    root_source: "
#import \"../common/vertex.wgsl\"

struct ProbeOut {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) value: vec4<f32>,
};

fn unit_quad_corner(corner: u32) -> vec3<f32> {
    switch corner {
        case 0u: { return vec3<f32>(-0.5, -0.5, 0.0); }
        case 1u: { return vec3<f32>(0.5, -0.5, 0.0); }
        case 2u: { return vec3<f32>(0.5, 0.5, 0.0); }
        default: { return vec3<f32>(-0.5, 0.5, 0.0); }
    }
}

fn cell_corner(tri_v: u32) -> vec2<f32> {
    switch tri_v {
        case 0u: { return vec2<f32>(0.0, 0.0); }
        case 1u: { return vec2<f32>(1.0, 0.0); }
        case 2u: { return vec2<f32>(1.0, 1.0); }
        case 3u: { return vec2<f32>(1.0, 1.0); }
        case 4u: { return vec2<f32>(0.0, 1.0); }
        default: { return vec2<f32>(0.0, 0.0); }
    }
}

@vertex
fn vs_probe(
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance_index: u32,
) -> ProbeOut {
    let col = vertex_index / 6u;
    let tri_v = vertex_index % 6u;
    let corner = col / 4u;
    let attr = col % 4u;

    var input: VertexInput;
    input.position = unit_quad_corner(corner);
    input.normal = vec3<f32>(0.0, 0.0, 1.0);
    input.uv = vec2<f32>(0.0, 0.0);
    input.color = vec4<f32>(1.0);
    input.tangent = vec4<f32>(1.0, 0.0, 0.0, 1.0);
    input.lightmap_uv = vec2<f32>(0.0, 0.0);

    let evaluated = transform_vertex(input, instance_index);
    var selected: vec4<f32>;
    switch attr {
        case 0u: { selected = evaluated.clip_position; }
        case 1u: { selected = vec4<f32>(evaluated.world_position, 1.0); }
        case 2u: { selected = vec4<f32>(evaluated.world_normal, 0.0); }
        default: { selected = evaluated.world_tangent; }
    }

    let c = cell_corner(tri_v);
    let x0 = -1.0 + f32(col) * (2.0 / 16.0);
    let x1 = -1.0 + f32(col + 1u) * (2.0 / 16.0);
    var out: ProbeOut;
    out.position = vec4<f32>(mix(x0, x1, c.x), mix(-1.0, 1.0, c.y), 0.0, 1.0);
    out.value = selected;
    return out;
}

@fragment
fn fs_probe(in: ProbeOut) -> @location(0) vec4<f32> {
    return in.value;
}
",
    includes: acacia_material::shader_registry::UNLIT_FORWARD.includes,
    define_sets: &[&[]],
};

pub(super) const PUBLIC_SURFACE_PROBE: &str = "
struct ProbeOut {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) value: vec4<f32>,
};

fn unit_quad_corner(corner: u32) -> vec3<f32> {
    switch corner {
        case 0u: { return vec3<f32>(-0.5, -0.5, 0.0); }
        case 1u: { return vec3<f32>(0.5, -0.5, 0.0); }
        case 2u: { return vec3<f32>(0.5, 0.5, 0.0); }
        default: { return vec3<f32>(-0.5, 0.5, 0.0); }
    }
}

fn cell_corner(tri_v: u32) -> vec2<f32> {
    switch tri_v {
        case 0u: { return vec2<f32>(0.0, 0.0); }
        case 1u: { return vec2<f32>(1.0, 0.0); }
        case 2u: { return vec2<f32>(1.0, 1.0); }
        case 3u: { return vec2<f32>(1.0, 1.0); }
        case 4u: { return vec2<f32>(0.0, 1.0); }
        default: { return vec2<f32>(0.0, 0.0); }
    }
}

@vertex
fn vs_probe(
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance_index: u32,
) -> ProbeOut {
    let col = vertex_index / 6u;
    let tri_v = vertex_index % 6u;
    let corner = col / 4u;
    let attr = col % 4u;

    var input: AcaciaSurfaceVertexInput;
    input.position = unit_quad_corner(corner);
    input.normal = vec3<f32>(0.0, 0.0, 1.0);
    input.uv = vec2<f32>(0.0, 0.0);
    input.color = vec4<f32>(1.0);
    input.tangent = vec4<f32>(1.0, 0.0, 0.0, 1.0);

    let evaluated = acacia_surface_vertex(input, instance_index);
    var selected: vec4<f32>;
    switch attr {
        case 0u: { selected = evaluated.clip_position; }
        case 1u: { selected = vec4<f32>(evaluated.world_position, 1.0); }
        case 2u: { selected = vec4<f32>(evaluated.world_normal, 0.0); }
        default: { selected = evaluated.world_tangent; }
    }

    let c = cell_corner(tri_v);
    let x0 = -1.0 + f32(col) * (2.0 / 16.0);
    let x1 = -1.0 + f32(col + 1u) * (2.0 / 16.0);
    var out: ProbeOut;
    out.position = vec4<f32>(mix(x0, x1, c.x), mix(-1.0, 1.0, c.y), 0.0, 1.0);
    out.value = selected;
    return out;
}

@fragment
fn fs_probe(in: ProbeOut) -> @location(0) vec4<f32> {
    return in.value;
}
";
