//! The blend equation and mixed MSAA coverage, isolated from sky integration.
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_gpu::api::*;
use acacia_gpu::{GpuDevice, TexturePool, TextureStore};
use acacia_material::{CameraUniformBuffer, CameraUniforms, PipelineTarget};
use acacia_render::RenderGraph;
use acacia_shader::{ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::{ShaderBackend, build_shader_library};
use glam::{Mat4, Vec3};

const SOURCE: &str = r#"
struct V { @builtin(position) position: vec4<f32> };
struct F { @location(0) color: vec4<f32>, @builtin(frag_depth) depth: f32 };
@vertex fn vs_main(@builtin(vertex_index) i: u32) -> V {
    return V(vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i & 2u) * 2 - 1), 0.5, 1.0));
}
@fragment fn fs_main(in: V, @builtin(sample_index) sample: u32) -> F {
    let background = in.position.x >= 2.0 || (in.position.x >= 1.0 && sample >= 2u);
    return F(vec4<f32>(8.0, 12.0, 16.0, 0.375), select(0.5, 1.0, background));
}
"#;
const SET: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "aerial_test_scene",
    root_path: "aerial_test_scene.wgsl",
    root_source: SOURCE,
    includes: &[],
    define_sets: &[&[]],
}];

pub(super) fn qualify(gpu: &GpuDevice) {
    let mut app = super::app(gpu);
    super::sky::add_view(&mut app, gpu);
    let proj = Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0));
    let camera = CameraUniforms {
        view: Mat4::IDENTITY.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: proj.to_cols_array_2d(),
        inv_view_proj: proj.to_cols_array_2d(),
        camera_position: [0.0; 3],
        near: 0.1,
        far: 1.0,
        frame_index: 0,
        _pad_before_vec3: [0.0; 2],
        _padding: [0.0; 3],
        pre_exposure: 1.0,
        unjittered_view_proj: proj.to_cols_array_2d(),
        prev_view_proj: proj.to_cols_array_2d(),
        jitter: [0.0; 2],
        prev_jitter: [0.0; 2],
    };
    let camera_handle = app.world.resource::<CameraUniformBuffer>().buffer;
    app.add_resource(acacia_render3d::SceneCameraBuffer(camera_handle));
    app.add_resource(acacia_post::AtmosphereApplyPipelines::default());
    super::sky::write_camera(&mut app, gpu, &camera);
    let library = build_shader_library(
        &[
            ("fixture", SET),
            ("post", acacia_post::shader_registry::POST3D_VARIANT_SETS),
            (
                "acacia-render",
                acacia_render::shader_registry::VARIANT_SETS,
            ),
        ],
        &ShaderBackend::tool_backends_for_target_os(std::env::consts::OS),
    )
    .unwrap();
    let module = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("aerial scene fixture"),
            package: library
                .package(&VariantKey::new("aerial_test_scene", BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    app.add_resource(
        acacia_render::DepthResolveGpu::new(
            gpu,
            library
                .package(&VariantKey::new("depth_resolve", BTreeSet::new()))
                .unwrap(),
            library
                .package(&VariantKey::new(
                    "depth_resolve",
                    BTreeSet::from(["MOTION".into()]),
                ))
                .unwrap(),
            library
                .package(&VariantKey::new(
                    "depth_resolve",
                    BTreeSet::from(["NEAREST_ALPHA".into()]),
                ))
                .unwrap(),
        )
        .unwrap(),
    );
    let scene_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("aerial scene fixture"),
            bind_group_layouts: &[],
            immediate_size: 0,
        })
        .unwrap();
    app.add_resource(ShaderVariantCache::new(Arc::new(library)));
    let mut worst = 0.0_f32;
    for samples in [1, 4] {
        for (atmosphere, fog) in [(true, false), (false, true), (true, true), (false, false)] {
            for slices in [1, 8] {
                let target = PipelineTarget {
                    hdr_format: TextureFormat::Rgba16Float,
                    depth_format: TextureFormat::Depth32Float,
                    sample_count: samples,
                };
                app.add_resource(acacia_render::RenderTargetSettings {
                    hdr_format: target.hdr_format,
                    depth_format: target.depth_format,
                    sample_count: samples,
                    ..Default::default()
                });
                let scene = gpu
                    .create_render_pipeline(&RenderPipelineDescriptor {
                        label: Some("aerial scene fixture"),
                        layout: Some(&scene_layout),
                        vertex: VertexState {
                            module: &module,
                            entry_point: Some("vs_main"),
                            buffers: &[],
                            compilation_options: Default::default(),
                        },
                        fragment: Some(FragmentState {
                            module: &module,
                            entry_point: Some("fs_main"),
                            targets: &[Some(ColorTargetState {
                                format: target.hdr_format,
                                blend: None,
                                write_mask: ColorWrites::ALL,
                            })],
                            compilation_options: Default::default(),
                        }),
                        primitive: PrimitiveState::default(),
                        depth_stencil: Some(DepthStencilState {
                            format: target.depth_format,
                            depth_write_enabled: Some(true),
                            depth_compare: Some(CompareFunction::Always),
                            stencil: Default::default(),
                            bias: Default::default(),
                        }),
                        multisample: MultisampleState {
                            count: samples,
                            ..Default::default()
                        },
                        multiview_mask: None,
                        cache: None,
                    })
                    .unwrap();
                let mut graph = RenderGraph::frame_scoped(3, 1);
                graph.set_sample_count(samples);
                graph.set_color_load();
                graph.set_depth_clear(true);
                let mut volumes = Vec::new();
                if atmosphere {
                    volumes.extend([
                        (
                            "atmosphere_aerial_luminance",
                            [1.0_f32, 2.0, 4.0, 1.0],
                            slices,
                        ),
                        (
                            "atmosphere_aerial_transmittance",
                            [0.2, 0.5, 0.8, 1.0],
                            slices,
                        ),
                    ]);
                }
                if fog {
                    volumes.push(("volumetric_volume", [0.5, 0.25, 1.0, 0.6], 4));
                }
                for (name, values, depth) in volumes {
                    let size = Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: depth,
                    };
                    let store = app.world.resource_mut::<TextureStore>();
                    let handle = store.create(
                        gpu,
                        &acacia_gpu::TextureDescriptor {
                            label: name,
                            size,
                            format: TextureFormat::Rgba16Float,
                            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: TextureDimension::D3,
                        },
                    );
                    let bytes: Vec<u8> = values
                        .repeat(depth as usize)
                        .iter()
                        .flat_map(|v| half::f16::from_f32(*v).to_bits().to_le_bytes())
                        .collect();
                    gpu.write_texture(
                        TexelCopyTextureInfo {
                            texture: store.texture(handle).unwrap(),
                            mip_level: 0,
                            origin: Origin3d::default(),
                            aspect: TextureAspect::All,
                        },
                        &bytes,
                        TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(8),
                            rows_per_image: Some(1),
                        },
                        size,
                    )
                    .unwrap();
                    graph.import_texture(name, handle);
                }
                graph.add_pass("scene", |b| {
                    b.write_color("hdr", target.hdr_format);
                    b.write_depth("depth", target.depth_format);
                    b.set_execute(move |ctx, _| {
                        let pass = ctx.pass();
                        pass.set_pipeline(&scene);
                        pass.draw(0..3, 0..1);
                    });
                });
                acacia_post::build_atmosphere_apply(&mut graph, &app.world);
                graph.keep_texture("hdr");
                super::execute(&mut app, gpu, &mut graph, &mut TexturePool::new());
                let handle = graph
                    .take_kept_textures()
                    .into_iter()
                    .find(|(name, _)| name == "hdr")
                    .unwrap()
                    .1;
                let actual = super::read_table(
                    &app,
                    gpu,
                    handle,
                    Extent3d {
                        width: 3,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                );
                let source = Vec3::new(8.0, 12.0, 16.0);
                let fraction = if slices == 1 { 0.5 } else { 1.0 };
                let mut expected = if atmosphere {
                    source * Vec3::ONE.lerp(Vec3::new(0.2, 0.5, 0.8), fraction)
                        + Vec3::new(1.0, 2.0, 4.0) * fraction
                } else {
                    source
                };
                let mut background = source;
                if fog {
                    let fog_light = Vec3::new(0.5, 0.25, 1.0);
                    expected = expected * 0.6 + fog_light;
                    background = source * 0.6 + fog_light;
                }
                let edge = if samples == 4 {
                    expected.lerp(background, 0.5)
                } else {
                    expected
                };
                for (got, want) in actual.iter().zip([expected, edge, background]) {
                    worst = worst.max((*got - want).abs().max_element());
                }
                if !fog {
                    assert_eq!(actual[2], source, "sky remains untouched without fog");
                }
                eprintln!(
                    "media composite atmosphere={atmosphere} fog={fog} samples={samples} slices={slices} actual={actual:?} error={worst}"
                );
            }
        }
    }
    // Twice the measured worst half-float blend/resolve error (0.012500763), rounded up.
    assert!(worst <= 0.03, "RGB blend/coverage error {worst}");
}
