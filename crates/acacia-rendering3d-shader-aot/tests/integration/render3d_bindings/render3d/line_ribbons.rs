//! The line pass's ribbon expansion, `shaders/line/ribbon.wgsl`, run in a
//! compute root on the GPU and read back against a CPU generator of the same
//! ribbon.

mod oracle;

use acacia_core::engine::script_slice;
use std::collections::BTreeSet;

use acacia_core::{Color, ShaderBackend};
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, Buffer, CommandEncoderDescriptor,
    ComputePassDescriptor, ComputePipeline, ComputePipelineDescriptor, PipelineCompilationOptions,
    PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_gpu_test_support::linked_gpu;
use acacia_line::{LineAlignment, LineRenderer, TextureMode};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor, BufferUsages,
    ShaderStages,
};
use acacia_shader::{ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use oracle::{
    MAX_ROUND_SUBDIVISIONS, RibbonOptions, RibbonVertex, generate_ribbon_with_options, interpolate_colors,
    interpolate_widths,
};

// World units. The GPU's normalize, acos, sin and cos may each differ from
// the CPU's by a few hundred ULP; half a width of about one unit turns that
// into well under a thousandth, while a side or cap turned the wrong way
// would be off by the width itself.
const POSITION_TOLERANCE: f32 = 2.0e-3;
// The cap's v is (1 - cos) / 2, so it carries the GPU's cosine error; u is a
// division of the same distances the CPU divides.
const UV_TOLERANCE: f32 = 1.0e-3;
const WORKGROUP: u32 = 64;

// How `ribbon.wgsl` reads a ribbon's flags.
const FLAG_TRANSFORM_Z: u32 = 1;
const TEXTURE_MODE_SHIFT: u32 = 1;
const FLAG_CLOSED: u32 = 8;

const EXPAND_SOURCE: &str = r#"
#import "ribbon.wgsl"

struct ExpandJob {
    camera: vec3<f32>,
    vertex_count: u32,
};

struct ExpandedVertex {
    position: vec4<f32>,
    uv: vec4<f32>,
    color: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> job: ExpandJob;

@group(0) @binding(1)
var<storage, read_write> expanded: array<ExpandedVertex>;

@compute @workgroup_size(64)
fn cs_expand(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= job.vertex_count) {
        return;
    }
    let ribbon_point = ribbon_vertex(id.x, job.camera);
    expanded[id.x] = ExpandedVertex(
        vec4<f32>(ribbon_point.position, 1.0),
        vec4<f32>(ribbon_point.uv, 0.0, 0.0),
        ribbon_point.color,
    );
}
"#;

/// A compute root beside the line shader, with the includes the line
/// shader registers, so it expands ribbons with the same `ribbon.wgsl`.
const EXPAND_SETS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "line_ribbon_expand",
    root_path: "shaders/line/ribbon_expand.wgsl",
    root_source: EXPAND_SOURCE,
    includes: acacia_line::shader_registry::VARIANT_SETS[0].includes,
    define_sets: &[&[]],
}];

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ExpandJob {
    camera: [f32; 3],
    vertex_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ExpandedVertex {
    position: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
}

struct Expander {
    pipeline: ComputePipeline,
    job_layout: BindGroupLayout,
    ribbon_layout: BindGroupLayout,
}

fn buffer_entry(binding: u32, ty: BufferBindingType) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn buffer(gpu: &GpuDevice, size: u64, usage: BufferUsages) -> Buffer {
    gpu.create_buffer(&BufferDescriptor::labeled("line ribbon readback", size, usage))
        .expect("line ribbon readback buffer")
}

fn bind(gpu: &GpuDevice, layout: &BindGroupLayout, buffers: &[&Buffer]) -> BindGroup {
    let entries: Vec<_> = buffers
        .iter()
        .zip(0..)
        .map(|(buffer, binding)| BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        })
        .collect();
    gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some("line ribbon readback"),
        layout,
        entries: &entries,
    })
    .expect("line ribbon readback bind group")
}

impl Expander {
    fn new(gpu: &GpuDevice) -> Self {
        let backends = [ShaderBackend::native_for_target_os(std::env::consts::OS)];
        let library = build_shader_library(&[("acacia-line", EXPAND_SETS)], &backends)
            .expect("bake the ribbon expansion for the local backend");
        let package = library
            .package(&VariantKey::new("line_ribbon_expand", BTreeSet::new()))
            .expect("ribbon expansion package");
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("line ribbon readback"),
                package,
            })
            .expect("ribbon expansion module");
        let layout = |entries| {
            gpu.create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries).with_label("line ribbon readback"))
                .expect("ribbon expansion layout")
        };
        let job_layout = layout(vec![
            buffer_entry(0, BufferBindingType::Uniform),
            buffer_entry(1, BufferBindingType::Storage { read_only: false }),
        ]);
        let ribbon_layout = layout(vec![buffer_entry(0, BufferBindingType::Storage { read_only: true })]);
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("line ribbon readback"),
                bind_group_layouts: &[Some(&job_layout), Some(&ribbon_layout)],
                immediate_size: 0,
            })
            .expect("ribbon expansion pipeline layout");
        let pipeline = gpu
            .create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some("line ribbon readback"),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some("cs_expand"),
                compilation_options: PipelineCompilationOptions::default(),
                cache: None,
            })
            .expect("ribbon expansion pipeline");
        Self {
            pipeline,
            job_layout,
            ribbon_layout,
        }
    }

    /// The first `vertex_count` vertices the line pass would draw the ribbon
    /// in `ribbon` with, from `camera`.
    fn expand(&self, gpu: &GpuDevice, ribbon: &[u8], vertex_count: u32, camera: Vec3) -> Vec<ExpandedVertex> {
        let job = ExpandJob {
            camera: camera.into(),
            vertex_count,
        };
        let output_size = u64::from(vertex_count) * size_of::<ExpandedVertex>() as u64;
        let ribbon_buffer = buffer(gpu, ribbon.len() as u64, BufferUsages::STORAGE | BufferUsages::COPY_DST);
        let job_buffer = buffer(
            gpu,
            size_of::<ExpandJob>() as u64,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        );
        let output = buffer(gpu, output_size, BufferUsages::STORAGE | BufferUsages::COPY_SRC);
        gpu.write_buffer(&ribbon_buffer, 0, ribbon)
            .expect("write the ribbon's points");
        gpu.write_buffer(&job_buffer, 0, bytemuck::bytes_of(&job))
            .expect("write the expansion job");
        let job_group = bind(gpu, &self.job_layout, &[&job_buffer, &output]);
        let ribbon_group = bind(gpu, &self.ribbon_layout, &[&ribbon_buffer]);

        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor::default());
        {
            let mut pass = encoder.begin_compute_pass(&ComputePassDescriptor::default());
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &job_group, &[]);
            pass.set_bind_group(1, &ribbon_group, &[]);
            pass.dispatch_workgroups(vertex_count.div_ceil(WORKGROUP), 1, 1);
        }
        let submission = gpu.submit(encoder.finish()).expect("expand the ribbon");
        let bytes = pollster::block_on(gpu.read_buffer(&output, 0..output_size, Some(submission)))
            .expect("read the expanded ribbon back");
        let (vertices, rest) = bytes.as_chunks::<{ size_of::<ExpandedVertex>() }>();
        assert!(rest.is_empty(), "the expansion reads back whole vertices");
        vertices
            .iter()
            .map(|vertex| bytemuck::pod_read_unaligned(vertex.as_slice()))
            .collect()
    }
}

/// What a line is drawn from besides its points.
#[derive(Clone, Copy, Debug)]
struct Shape {
    start_width: f32,
    end_width: f32,
    start_color: [f32; 4],
    end_color: [f32; 4],
    /// The entity's Z axis, for `LineAlignment::TransformZ`.
    transform_z: Vec3,
    alignment: LineAlignment,
    texture_mode: TextureMode,
    corner_vertices: u32,
    end_cap_vertices: u32,
    closed: bool,
}

/// The ribbon a line hands the GPU, laid out as `ribbon.wgsl` reads it:
/// eight 32-bit params, then nine floats a point for its position, width,
/// colour and distance from the first point. Width and colour run from the
/// start to the end along the open line.
fn ribbon_bytes(positions: &[Vec3], shape: &Shape) -> Vec<u8> {
    let widths = interpolate_widths(positions, shape.start_width, shape.end_width);
    let colors = interpolate_colors(positions, &shape.start_color, &shape.end_color);
    let mut distances = Vec::with_capacity(positions.len());
    let mut distance = 0.0_f32;
    let mut previous = positions[0];
    for &position in positions {
        distance += position.distance(previous);
        previous = position;
        distances.push(distance);
    }
    let closed = shape.closed && positions.len() > 2;
    let total_length = if closed {
        distance + positions[positions.len() - 1].distance(positions[0])
    } else {
        distance
    };
    let mut flags = (shape.texture_mode as u32) << TEXTURE_MODE_SHIFT;
    if shape.alignment == LineAlignment::TransformZ {
        flags |= FLAG_TRANSFORM_Z;
    }
    if closed {
        flags |= FLAG_CLOSED;
    }
    let end_cap_vertices = if closed {
        0
    } else {
        shape.end_cap_vertices.min(MAX_ROUND_SUBDIVISIONS)
    };

    let mut words: Vec<u32> = shape.transform_z.to_array().map(f32::to_bits).to_vec();
    words.extend([
        total_length.to_bits(),
        u32::try_from(positions.len()).expect("a test line's point count"),
        shape.corner_vertices.min(MAX_ROUND_SUBDIVISIONS),
        end_cap_vertices,
        flags,
    ]);
    for (index, position) in positions.iter().enumerate() {
        words.extend(position.to_array().map(f32::to_bits));
        words.push(widths[index].max(0.0).to_bits());
        words.extend(colors[index].map(f32::to_bits));
        words.push(distances[index].to_bits());
    }
    bytemuck::cast_slice(&words).to_vec()
}

/// The vertices the line component draws its ribbon with, through the
/// `acacia-line` API.
fn component_vertex_count(positions: &[Vec3], shape: &Shape) -> u32 {
    let color = |[r, g, b, a]: [f32; 4]| Color::new(r, g, b, a);
    let mut line = LineRenderer::default()
        .with_start_width(shape.start_width)
        .unwrap()
        .with_end_width(shape.end_width)
        .unwrap()
        .with_start_color(color(shape.start_color))
        .with_end_color(color(shape.end_color))
        .with_corner_vertices(shape.corner_vertices)
        .with_end_cap_vertices(shape.end_cap_vertices)
        .with_alignment(shape.alignment)
        .with_texture_mode(shape.texture_mode)
        .with_loop_line(shape.closed);
    line.set_positions(script_slice(positions)).unwrap();
    acacia_line::engine::rebuild_line_ribbon(&mut line, None);
    acacia_line::engine::LineRendererState::of(&line).ribbon.vertex_count()
}

/// One line drawn the way a `LineRenderer` would ask for it.
struct Case {
    name: &'static str,
    points: &'static [[f32; 3]],
    shape: Shape,
    camera: Vec3,
}

const ZIGZAG: &[[f32; 3]] = &[
    [0.0, 0.0, 0.0],
    [2.0, 0.5, 0.0],
    [3.0, 2.0, 0.5],
    [5.0, 2.5, -0.5],
    [6.0, 4.0, 0.0],
];
const LOOP: &[[f32; 3]] = &[[0.0, 0.0, 0.0], [3.0, 0.0, 0.5], [3.0, 3.0, 0.0], [0.0, 3.0, -0.5]];
const PAIR: &[[f32; 3]] = &[[-1.0, 0.5, 0.0], [2.0, 1.0, 0.5]];
/// A line along the very axis it is aligned to has no side of its own, so
/// both generators fall back to the same fixed one.
const ALONG_Z: &[[f32; 3]] = &[[0.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.0, 0.0, 5.0]];

const MAIN_CAMERA: Vec3 = Vec3::new(1.0, 2.0, 10.0);
/// A second camera, off to the side and behind, that the line pass expands
/// the same ribbon for when it draws that camera's output.
const OTHER_CAMERA: Vec3 = Vec3::new(-6.0, 7.0, -8.0);

fn shape(alignment: LineAlignment, texture_mode: TextureMode) -> Shape {
    Shape {
        start_width: 1.5,
        end_width: 0.25,
        start_color: [1.0, 0.25, 0.0, 1.0],
        end_color: [0.0, 0.5, 1.0, 0.5],
        transform_z: if alignment == LineAlignment::TransformZ {
            Vec3::new(0.3, 0.4, 0.866).normalize()
        } else {
            Vec3::Z
        },
        alignment,
        texture_mode,
        corner_vertices: 0,
        end_cap_vertices: 0,
        closed: false,
    }
}

fn cases() -> Vec<Case> {
    let view = |texture_mode| shape(LineAlignment::View, texture_mode);
    let transform_z = |texture_mode| shape(LineAlignment::TransformZ, texture_mode);
    vec![
        Case {
            name: "averaged joins, stretched",
            points: ZIGZAG,
            shape: view(TextureMode::Stretch),
            camera: MAIN_CAMERA,
        },
        Case {
            name: "averaged joins, from another camera",
            points: ZIGZAG,
            shape: view(TextureMode::Stretch),
            camera: OTHER_CAMERA,
        },
        Case {
            name: "corner fans, tiled",
            points: ZIGZAG,
            shape: Shape {
                corner_vertices: 3,
                ..view(TextureMode::Tile)
            },
            camera: MAIN_CAMERA,
        },
        Case {
            name: "round caps, distributed per segment",
            points: ZIGZAG,
            shape: Shape {
                end_cap_vertices: 4,
                ..view(TextureMode::DistributePerSegment)
            },
            camera: MAIN_CAMERA,
        },
        Case {
            name: "corner fans and caps along the transform's Z",
            points: ZIGZAG,
            shape: Shape {
                corner_vertices: 2,
                end_cap_vertices: 2,
                ..transform_z(TextureMode::Stretch)
            },
            camera: OTHER_CAMERA,
        },
        Case {
            name: "the most corner and cap sections",
            points: ZIGZAG,
            shape: Shape {
                corner_vertices: 100,
                end_cap_vertices: 100,
                ..view(TextureMode::Tile)
            },
            camera: OTHER_CAMERA,
        },
        Case {
            name: "two points with caps",
            points: PAIR,
            shape: Shape {
                end_cap_vertices: 1,
                ..view(TextureMode::Stretch)
            },
            camera: MAIN_CAMERA,
        },
        Case {
            name: "closed loop, averaged joins, tiled",
            points: LOOP,
            shape: Shape {
                closed: true,
                ..view(TextureMode::Tile)
            },
            camera: MAIN_CAMERA,
        },
        Case {
            name: "closed loop, corner fans, no caps, along the transform's Z",
            points: LOOP,
            shape: Shape {
                closed: true,
                corner_vertices: 4,
                end_cap_vertices: 3,
                ..transform_z(TextureMode::DistributePerSegment)
            },
            camera: MAIN_CAMERA,
        },
        Case {
            name: "closed loop, stretched, from another camera",
            points: LOOP,
            shape: Shape {
                closed: true,
                corner_vertices: 1,
                ..view(TextureMode::Stretch)
            },
            camera: OTHER_CAMERA,
        },
        Case {
            name: "a line along its alignment axis",
            points: ALONG_Z,
            shape: Shape {
                transform_z: Vec3::Z,
                end_cap_vertices: 2,
                ..transform_z(TextureMode::Stretch)
            },
            camera: MAIN_CAMERA,
        },
    ]
}

/// The vertices of the CPU generator's triangle list, in draw order.
fn oracle(case: &Case, positions: &[Vec3]) -> Vec<RibbonVertex> {
    let shape = &case.shape;
    let (vertices, indices) = generate_ribbon_with_options(
        positions,
        &interpolate_widths(positions, shape.start_width, shape.end_width),
        &interpolate_colors(positions, &shape.start_color, &shape.end_color),
        case.camera,
        shape.transform_z,
        shape.alignment,
        shape.texture_mode,
        RibbonOptions {
            corner_vertices: shape.corner_vertices,
            end_cap_vertices: shape.end_cap_vertices,
            closed: shape.closed,
        },
    );
    indices.iter().map(|&index| vertices[index as usize]).collect()
}

fn max_error(actual: &[f32], expected: &[f32]) -> f32 {
    actual
        .iter()
        .zip(expected)
        .map(|(actual, expected)| (actual - expected).abs())
        .fold(0.0, f32::max)
}

#[test]
fn gpu_expansion_matches_the_cpu_generator() {
    let Some(gpu) = linked_gpu() else { return };
    let expander = Expander::new(&gpu);
    for case in cases() {
        let positions: Vec<Vec3> = case.points.iter().copied().map(Vec3::from).collect();
        let expected = oracle(&case, &positions);
        let name = case.name;
        let vertex_count = component_vertex_count(&positions, &case.shape);
        assert_eq!(vertex_count as usize, expected.len(), "{name}: vertex count");

        let actual = expander.expand(&gpu, &ribbon_bytes(&positions, &case.shape), vertex_count, case.camera);
        assert_eq!(actual.len(), expected.len(), "{name}: vertices read back");
        for (index, (actual, expected)) in actual.iter().zip(&expected).enumerate() {
            let position_error = max_error(&actual.position[..3], &expected.position);
            let uv_error = max_error(&actual.uv[..2], &expected.uv);
            assert!(
                position_error <= POSITION_TOLERANCE && uv_error <= UV_TOLERANCE && actual.color == expected.color,
                "{name}, vertex {index}: position off by {position_error}, uv by {uv_error}; \
                 GPU {actual:?}, CPU {expected:?}"
            );
        }
    }
}
