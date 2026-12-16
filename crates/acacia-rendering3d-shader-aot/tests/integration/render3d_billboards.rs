//! GPU vertex-shader billboard orientation against the CPU reference maths,
//! across both `shaders/common/vertex.wgsl` and the public surface ABI
//! `shaders/public/render/surface.wgsl`, plus live multi-view camera orbits.

use std::collections::BTreeSet;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_3};

use acacia_core::{AssetId, Color as CoreColor};
use acacia_ecs::WorldTransform3D;
use acacia_gpu::api::{
    CommandEncoderDescriptor, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{BindGroupStore, BufferStore, CachedBindGroupEntry, FrameUploadBatch, SamplerCache, TextureStore};
use acacia_material::{AlphaMode, CameraUniformBuffer, CameraUniforms, MaterialStore, UnlitMaterial};
use acacia_render::camera::{CurrentRenderView, RenderViewSpace};
use acacia_render3d::{
    BillboardRenderer, Camera3D, INSTANCE_FLAG_BILLBOARD, InstanceData, InstanceTable, MaterialId, ProjectionType,
    billboard_bounding_radius, billboard_extents, billboard_instance_matrix, create_instance_records_binding,
    create_instance_table_layout, sanitize_billboard_size,
};
use acacia_rhi::{
    AttachmentOps, BindGroupLayoutDescriptor, Color, ColorTargetState, ColorWrites, Extent3d, LoadOp, MultisampleState,
    Origin3d, PrimitiveState, StoreOp, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
};
use acacia_shader::{ShaderVariantSet, VariantKey};
use acacia_shader_aot::{ProjectShaderSource, SURFACE_SHADER_IMPORT, build_player_shader_library};
use bytemuck::Zeroable;
use glam::{EulerRot, Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

use crate::scene_fixture::{Pixel, composed_mixed_app, pixel, render};
use acacia_shader_test_support::shader_backend;

/// Maximum difference per vector component (scaled by `max(|want|, 1.0)`)
/// between the GPU vertex shader output and the independent CPU reference
/// maths. Accounts for single-precision FMA and reciprocal-sqrt rounding in
/// `look_at` view-matrix axis extraction and basis normalization.
const ORIENTATION_TOLERANCE: f32 = 1e-5;

const PROBE_WIDTH: u32 = 16;

const COMMON_VERTEX_PROBE: ShaderVariantSet = ShaderVariantSet {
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

const PUBLIC_SURFACE_PROBE: &str = "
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

const UNIT_QUAD_CORNERS: [Vec3; 4] = [
    Vec3::new(-0.5, -0.5, 0.0),
    Vec3::new(0.5, -0.5, 0.0),
    Vec3::new(0.5, 0.5, 0.0),
    Vec3::new(-0.5, 0.5, 0.0),
];

/// Independent CPU reference maths for billboard orientation.
fn cpu_safe_normalize(value: Vec3, fallback: Vec3) -> Vec3 {
    let len = value.length();
    if len.is_finite() && len > f32::EPSILON {
        value / len
    } else {
        fallback
    }
}

fn cpu_reference_billboard_model_matrix(
    center: Vec3,
    size: Vec2,
    transform_scale: Vec3,
    camera_transform: &WorldTransform3D,
) -> Mat4 {
    let camera_forward = camera_transform.rotation * Vec3::Z;
    let normal = cpu_safe_normalize(
        camera_transform.position - center,
        cpu_safe_normalize(-camera_forward, Vec3::Z),
    );
    let up_hint = camera_transform.rotation * Vec3::Y;
    let fallback_up = if normal.y.abs() < 0.95 { Vec3::Y } else { Vec3::X };
    let fallback_right = cpu_safe_normalize(fallback_up.cross(normal), Vec3::X);
    let right = cpu_safe_normalize(up_hint.cross(normal), fallback_right);
    let up = cpu_safe_normalize(normal.cross(right), Vec3::Y);

    let size = sanitize_billboard_size(size);
    let sx = if transform_scale.x.is_finite() {
        transform_scale.x.abs().max(0.001)
    } else {
        1.0
    };
    let sy = if transform_scale.y.is_finite() {
        transform_scale.y.abs().max(0.001)
    } else {
        1.0
    };
    Mat4::from_cols(
        (right * (size.x * sx)).extend(0.0),
        (up * (size.y * sy)).extend(0.0),
        normal.extend(0.0),
        center.extend(1.0),
    )
}

fn cpu_reference_transform_tangent(model: Mat4, tangent: Vec4, world_normal: Vec3) -> Vec4 {
    let transformed = (model * Vec4::new(tangent.x, tangent.y, tangent.z, 0.0)).truncate();
    let orthogonal = transformed - world_normal * world_normal.dot(transformed);
    let world_tangent = orthogonal.normalize();
    let linear = Mat3::from_cols(
        model.x_axis.truncate(),
        model.y_axis.truncate(),
        model.z_axis.truncate(),
    );
    let mirror_sign = if linear.determinant() >= 0.0 { 1.0 } else { -1.0 };
    world_tangent.extend(tangent.w * mirror_sign)
}

fn build_camera_uniforms(camera: &Camera3D, transform: &WorldTransform3D) -> (CameraUniforms, Mat4) {
    let view_matrix = camera.view_matrix(transform);
    let proj = camera.projection_matrix();
    let view_proj = proj * view_matrix;
    let view = CurrentRenderView::new(None, RenderViewSpace::World3D, view_proj, transform.rotation, None);
    let uniforms = CameraUniforms {
        view: view_matrix.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: transform.position.to_array(),
        near: camera.near(),
        far: camera.far(),
        frame_index: 1,
        _pad_before_vec3: [0.0; 2],
        _padding: [0.0; 3],
        pre_exposure: 1.0,
        unjittered_view_proj: view.unjittered_view_projection.to_cols_array_2d(),
        prev_view_proj: view.previous_view_projection.to_cols_array_2d(),
        jitter: view.jitter.to_array(),
        prev_jitter: view.previous_jitter.to_array(),
    };
    (uniforms, view_proj)
}

fn billboard_record(center: Vec3, size: Vec2, scale: Vec3) -> InstanceData {
    let extents = billboard_extents(size, scale);
    let base = billboard_instance_matrix(center, extents).to_cols_array_2d();
    InstanceData {
        model_matrix: base,
        previous_model_matrix: base,
        bounds_center: center.to_array(),
        bounds_radius: billboard_bounding_radius(size, scale),
        flags: INSTANCE_FLAG_BILLBOARD,
        ..InstanceData::zeroed()
    }
}

fn assert_vec4_close(got: [f32; 4], want: Vec4, label: &str) {
    for (lane, (g, w)) in got.into_iter().zip(want.to_array()).enumerate() {
        let bound = ORIENTATION_TOLERANCE * w.abs().max(1.0);
        assert!(
            (g - w).abs() <= bound,
            "{label}[{lane}]: got {g}, want {w} (diff {}, bound {bound})",
            (g - w).abs()
        );
    }
}

#[test]
fn vertex_shader_billboard_orientation_matches_cpu_reference_maths() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let project_source = ProjectShaderSource {
        library_key: "project://billboard_public_surface_probe".to_string(),
        virtual_path: "assets/shaders/billboard_public_surface_probe.wgsl".to_string(),
        source: format!("#import \"{SURFACE_SHADER_IMPORT}\"\n{PUBLIC_SURFACE_PROBE}"),
    };
    let (library, _) = build_player_shader_library(
        &[("billboard-probe", &[COMMON_VERTEX_PROBE])],
        std::slice::from_ref(&project_source),
        &[],
        &[shader_backend(&gpu)],
        None,
        &|| false,
    )
    .expect("compile billboard probe shaders");

    let mut buffers = BufferStore::new();
    let mut groups = BindGroupStore::new();
    let mut camera_ub = CameraUniformBuffer::new(&gpu, &mut buffers, &mut groups);
    let empty_layout = groups.create_layout(&gpu, &BindGroupLayoutDescriptor::new(Vec::new()));
    let empty_bg = groups
        .create_group(
            &gpu,
            empty_layout,
            &[] as &[CachedBindGroupEntry],
            &buffers,
            &TextureStore::new(),
            &SamplerCache::new(),
        )
        .unwrap();
    let table_layout = create_instance_table_layout(&gpu, &mut groups);

    struct Case {
        label: &'static str,
        record: InstanceData,
        expected_model: Box<dyn Fn(&WorldTransform3D) -> Mat4>,
        camera_transform: WorldTransform3D,
    }

    let mesh_pose = Mat4::from_scale_rotation_translation(
        Vec3::new(1.5, 2.25, 0.75),
        Quat::from_euler(EulerRot::YXZ, 0.4, -0.3, 0.2),
        Vec3::new(-2.0, 1.0, 7.0),
    );
    let cases = [
        Case {
            label: "front_on_perspective",
            record: billboard_record(Vec3::new(0.0, 0.0, 4.0), Vec2::new(2.0, 3.0), Vec3::ONE),
            expected_model: Box::new(|cam| {
                cpu_reference_billboard_model_matrix(Vec3::new(0.0, 0.0, 4.0), Vec2::new(2.0, 3.0), Vec3::ONE, cam)
            }),
            camera_transform: WorldTransform3D {
                position: Vec3::new(0.0, 0.0, -6.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
        Case {
            label: "off_axis_rolled_non_uniform_scale",
            record: billboard_record(
                Vec3::new(-1.5, 2.25, 6.0),
                Vec2::new(1.75, 0.8),
                Vec3::new(2.5, -1.4, 3.0),
            ),
            expected_model: Box::new(|cam| {
                cpu_reference_billboard_model_matrix(
                    Vec3::new(-1.5, 2.25, 6.0),
                    Vec2::new(1.75, 0.8),
                    Vec3::new(2.5, -1.4, 3.0),
                    cam,
                )
            }),
            camera_transform: WorldTransform3D {
                position: Vec3::new(7.5, -3.2, -4.0),
                rotation: Quat::from_euler(EulerRot::YXZ, -0.6, 0.35, 0.42),
                scale: Vec3::ONE,
            },
        },
        Case {
            label: "steep_vertical_fallback_up_x",
            record: billboard_record(Vec3::new(2.0, 1.0, -3.0), Vec2::new(3.0, 1.5), Vec3::ONE),
            expected_model: Box::new(|cam| {
                cpu_reference_billboard_model_matrix(Vec3::new(2.0, 1.0, -3.0), Vec2::new(3.0, 1.5), Vec3::ONE, cam)
            }),
            camera_transform: WorldTransform3D {
                position: Vec3::new(2.0, 15.0, -3.0),
                // Camera up_hint = rotation * +Y = +Y, parallel to normal = +Y (|normal.y| == 1.0 >= 0.95).
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
        Case {
            label: "collinear_up_hint_shallow_fallback_up_y",
            record: billboard_record(Vec3::new(2.0, 1.0, 3.0), Vec2::new(1.2, 2.4), Vec3::ONE),
            expected_model: Box::new(|cam| {
                cpu_reference_billboard_model_matrix(Vec3::new(2.0, 1.0, 3.0), Vec2::new(1.2, 2.4), Vec3::ONE, cam)
            }),
            camera_transform: WorldTransform3D {
                position: Vec3::new(2.0, 1.0, 9.0),
                // Camera up_hint = rotation * +Y = +Z, parallel to normal = +Z (|normal.y| == 0.0 < 0.95).
                rotation: Quat::from_rotation_x(FRAC_PI_2),
                scale: Vec3::ONE,
            },
        },
        Case {
            label: "coincident_camera_center_forward_fallback",
            record: billboard_record(Vec3::new(-4.0, 2.0, 5.0), Vec2::new(2.0, 1.0), Vec3::splat(1.5)),
            expected_model: Box::new(|cam| {
                cpu_reference_billboard_model_matrix(
                    Vec3::new(-4.0, 2.0, 5.0),
                    Vec2::new(2.0, 1.0),
                    Vec3::splat(1.5),
                    cam,
                )
            }),
            camera_transform: WorldTransform3D {
                position: Vec3::new(-4.0, 2.0, 5.0),
                rotation: Quat::from_euler(EulerRot::YXZ, 0.5, -0.25, 0.1),
                scale: Vec3::ONE,
            },
        },
        Case {
            label: "sanitized_negative_and_zero_extents",
            record: billboard_record(
                Vec3::new(0.5, -0.5, 8.0),
                Vec2::new(-2.0, 0.0),
                Vec3::new(0.0, 3.0, 1.0),
            ),
            expected_model: Box::new(|cam| {
                cpu_reference_billboard_model_matrix(
                    Vec3::new(0.5, -0.5, 8.0),
                    Vec2::new(-2.0, 0.0),
                    Vec3::new(0.0, 3.0, 1.0),
                    cam,
                )
            }),
            camera_transform: WorldTransform3D {
                position: Vec3::new(-1.0, 0.75, -2.0),
                rotation: Quat::from_euler(EulerRot::YXZ, 0.2, -0.1, -0.3),
                scale: Vec3::ONE,
            },
        },
        Case {
            label: "ordinary_mesh_passthrough",
            record: InstanceData {
                model_matrix: mesh_pose.to_cols_array_2d(),
                previous_model_matrix: mesh_pose.to_cols_array_2d(),
                flags: 0,
                ..InstanceData::zeroed()
            },
            expected_model: Box::new(move |_| mesh_pose),
            camera_transform: WorldTransform3D {
                position: Vec3::new(3.0, 2.0, -5.0),
                rotation: Quat::from_euler(EulerRot::YXZ, -0.4, 0.2, 0.15),
                scale: Vec3::ONE,
            },
        },
    ];

    let records: Vec<InstanceData> = cases.iter().map(|case| case.record).collect();
    let (_, instances_bg) =
        create_instance_records_binding(&gpu, &mut buffers, &mut groups, table_layout, &records).unwrap();

    let pipeline_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("billboard_probe_layout"),
            bind_group_layouts: &[
                Some(groups.get_layout(camera_ub.layout).unwrap()),
                Some(groups.get_layout(empty_layout).unwrap()),
                Some(groups.get_layout(table_layout).unwrap()),
            ],
            immediate_size: 0,
        })
        .unwrap();

    let build_pipeline = |key: &str| {
        let shader = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some(key),
                package: library.package(&VariantKey::new(key, BTreeSet::new())).unwrap(),
            })
            .unwrap();
        gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some(key),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_probe"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_probe"),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba32Float,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
        .unwrap()
    };

    let pipelines = [
        ("common_vertex", build_pipeline(COMMON_VERTEX_PROBE.name)),
        ("public_surface", build_pipeline(project_source.library_key.as_str())),
    ];

    let target = gpu
        .create_texture(
            &TextureDescriptor::new(
                Extent3d {
                    width: PROBE_WIDTH,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba32Float,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("billboard_probe_target"),
        )
        .unwrap();
    let target_view = target.create_view(&Default::default());

    let camera = Camera3D {
        projection_type: ProjectionType::Perspective {
            fov_y: FRAC_PI_3,
            aspect: 16.0 / 9.0,
            near: 0.1,
            far: 500.0,
        },
        ..Default::default()
    };

    for (slot, case) in cases.iter().enumerate() {
        let (uniforms, view_proj) = build_camera_uniforms(&camera, &case.camera_transform);
        let mut uploads = FrameUploadBatch::new();
        camera_ub.queue_upload(&mut uploads, &buffers, &uniforms);
        camera_ub.submit_uploads(&gpu, &buffers, &mut uploads).unwrap();

        let expected_model = (case.expected_model)(&case.camera_transform);

        for (pipeline_label, pipeline) in &pipelines {
            let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("billboard_probe_draw"),
            });
            {
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &target_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: AttachmentOps {
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, groups.get_group(camera_ub.bind_group).unwrap(), &[]);
                pass.set_bind_group(1, groups.get_group(empty_bg).unwrap(), &[]);
                pass.set_bind_group(2, groups.get_group(instances_bg).unwrap(), &[]);
                pass.draw(0..PROBE_WIDTH * 6, slot as u32..slot as u32 + 1);
            }
            gpu.submit(encoder.finish()).unwrap();

            let bytes = crate::readback::texture_bytes(
                &gpu,
                &target,
                0,
                Origin3d::default(),
                Extent3d {
                    width: PROBE_WIDTH,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                16,
            );
            let texels: &[[f32; 4]] = bytemuck::cast_slice(&bytes);
            assert_eq!(texels.len(), PROBE_WIDTH as usize);

            for (corner_idx, corner) in UNIT_QUAD_CORNERS.into_iter().enumerate() {
                let want_world = expected_model * corner.extend(1.0);
                let want_clip = view_proj * want_world;
                let want_normal = (expected_model * Vec4::Z).truncate().normalize();
                let want_tangent =
                    cpu_reference_transform_tangent(expected_model, Vec4::new(1.0, 0.0, 0.0, 1.0), want_normal);

                let base = corner_idx * 4;
                let ctx = format!("{pipeline_label}::{}::corner{corner_idx}", case.label);
                assert_vec4_close(texels[base], want_clip, &format!("{ctx}::clip_position"));
                assert_vec4_close(
                    texels[base + 1],
                    want_world.truncate().extend(1.0),
                    &format!("{ctx}::world_position"),
                );
                assert_vec4_close(
                    texels[base + 2],
                    want_normal.extend(0.0),
                    &format!("{ctx}::world_normal"),
                );
                assert_vec4_close(texels[base + 3], want_tangent, &format!("{ctx}::world_tangent"));
            }
        }
    }
}

#[test]
fn live_app_billboards_face_orbiting_cameras_without_instance_rewrites() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = composed_mixed_app(&gpu, false, &[], false, 1);
    app.world.get_component_mut::<Camera3D>(camera).unwrap().projection_type = ProjectionType::Perspective {
        fov_y: FRAC_PI_3,
        aspect: 1.0,
        near: 0.1,
        far: 200.0,
    };

    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        material,
        UnlitMaterial {
            base_color: CoreColor::new(0.0, 0.0, 1.0, 1.0),
            alpha_mode: AlphaMode::Opaque,
            ..Default::default()
        },
    );

    let billboard = app.world.spawn();
    app.world.add_component(
        billboard,
        BillboardRenderer {
            material,
            size: Vec2::splat(24.0),
            ..Default::default()
        },
    );
    app.world.add_component(
        billboard,
        WorldTransform3D {
            position: Vec3::new(0.0, 0.0, 30.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );

    // Front view (+Z): the blue billboard covers the center over the red clear color.
    let front_pixels = render(&mut app, &target, &gpu);
    assert!(
        Pixel::Bluish.matches(pixel(&front_pixels, 32)),
        "front camera must see the billboard at screen center: {:?}",
        pixel(&front_pixels, 32)
    );

    let read_gpu_record = |app: &acacia_app::App| -> Vec<u8> {
        let table = app.world.resource::<InstanceTable>();
        assert_eq!(table.pending_upload_count(), 0);
        let slot = table.slot_of(billboard).expect("billboard holds an instance slot");
        let buffers = app.world.resource::<BufferStore>();
        let buffer = buffers.get(table.buffer().expect("GPU instance table buffer")).unwrap();
        let size = std::mem::size_of::<InstanceData>() as u64;
        let start = u64::from(slot) * size;
        pollster::block_on(gpu.read_buffer(buffer, start..start + size, None)).unwrap()
    };

    let before_bytes = read_gpu_record(&app);
    let before_record: InstanceData = bytemuck::pod_read_unaligned(&before_bytes);
    assert_eq!(before_record.flags, INSTANCE_FLAG_BILLBOARD);

    // Orbit the camera 90 degrees to (+30, 0, 30) looking -X toward (0, 0, 30).
    // An unoriented XY quad would be edge-on and invisible; the vertex shader
    // rotates the billboard toward the view while leaving its GPU record untouched.
    *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = WorldTransform3D {
        position: Vec3::new(30.0, 0.0, 30.0),
        rotation: Quat::from_rotation_y(-FRAC_PI_2),
        scale: Vec3::ONE,
    };

    let side_pixels = render(&mut app, &target, &gpu);
    assert!(
        Pixel::Bluish.matches(pixel(&side_pixels, 32)),
        "90-degree orbited camera must see the vertex-oriented billboard: {:?}",
        pixel(&side_pixels, 32)
    );
    let after_bytes = read_gpu_record(&app);
    assert_eq!(
        after_bytes, before_bytes,
        "camera orbit must not rewrite the billboard's GPU InstanceData record"
    );
}
