use super::*;

pub(super) const SIZE: u32 = 96;

pub(super) struct Scene {
    pub(super) app: App,
    pub(super) target: FrameTarget,
    pub(super) owner: StaticInstanceOwner,
    pub(super) mesh: acacia_loader::Handle<Mesh>,
    pub(super) material: MaterialId,
    pub(super) camera: Entity,
}

impl Scene {
    pub(super) fn new(gpu: &GpuDevice) -> Self {
        let backend = match gpu.backend().id {
            acacia_gpu::BackendId::METAL => ShaderBackend::Metal,
            acacia_gpu::BackendId::VULKAN => ShaderBackend::Ash,
            acacia_gpu::BackendId::WGPU => ShaderBackend::Wgpu,
            backend => panic!("unsupported renderer backend: {backend:?}"),
        };
        let shaders = acacia_shader_aot::build_shader_library(
            &[
                (
                    "acacia-material",
                    acacia_material::shader_registry::SHADER_VARIANT_SETS,
                ),
                (
                    "acacia-light3d",
                    acacia_light3d::shader_registry::VARIANT_SETS,
                ),
                (
                    "acacia-render3d",
                    acacia_render3d::shader_registry::VARIANT_SETS,
                ),
                (
                    "acacia-render",
                    acacia_render::shader_registry::VARIANT_SETS,
                ),
                ("acacia-post", acacia_post::shader_registry::VARIANT_SETS),
            ],
            &[backend],
        )
        .unwrap();
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_resource(ShaderVariantCache::new(Arc::new(shaders)));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(acacia_render3d::RenderPlugin3D);
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_material::LitPlugin);
        app.add_plugin(acacia_material::PbrPlugin);
        app.add_resource(acacia_render::ScreenSize {
            width: SIZE,
            height: SIZE,
        });
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        app.world.register_component::<RenderLayers>("RenderLayers");
        let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
            .with_debug_readback()
            .with_usage(acacia_gpu::TextureUsages::COPY_DST)
            .create(gpu, app.world.resource_mut::<TextureStore>());
        app.add_resource(target.clone());
        let camera = app.world.spawn();
        app.world.add_component(
            camera,
            Camera3D {
                projection: Projection::Orthographic {
                    left: -3.0,
                    right: 3.0,
                    bottom: -3.0,
                    top: 3.0,
                    near: 0.1,
                    far: 20.0,
                },
                clear_mode: CameraClearMode::SolidColor,
                clear_color: [0.0, 0.0, 0.0, 1.0],
                ..Default::default()
            },
        );
        app.world.add_component(
            camera,
            GlobalTransform3D {
                position: Vec3::new(0.0, 0.0, 6.0),
                rotation: Quat::from_rotation_y(std::f32::consts::PI),
                scale: Vec3::ONE,
            },
        );
        let owner = StaticInstanceOwner {
            entity: app.world.spawn(),
            key: 0,
        };
        app.world.add_component(owner.entity, RenderLayers(1));
        let mesh = acacia_shader_test_support::loaded(acacia_mesh::primitives::cube_mesh());
        let material = MaterialId(AssetId::new());
        app.world.resource_mut::<MaterialStore>().insert(
            material,
            UnlitMaterial {
                base_color: [1.0, 0.0, 0.0, 1.0],
                ..Default::default()
            },
        );
        Self {
            app,
            target,
            owner,
            mesh,
            material,
            camera,
        }
    }

    pub(super) fn insert(&mut self, offset: f32) {
        // A sentinel before the drawn range catches a lost first-instance offset.
        let instances = [100.0, -2.0, 0.0, 2.0].map(|x| InstanceData {
            model_matrix: Mat4::from_translation(Vec3::new(x + offset, 0.0, 0.0))
                .to_cols_array_2d(),
            entity_index: self.owner.entity.index(),
            ..InstanceData::zeroed()
        });
        self.app
            .world
            .resource_mut::<StaticInstanceBatches>()
            .insert(
                self.owner,
                instances.to_vec(),
                vec![StaticInstanceBatch {
                    mesh: self.mesh.clone(),
                    material: self.material,
                    range: InstanceRange { first: 1, count: 3 },
                    bounds: BoundingBox {
                        min: [offset - 2.5, -0.5, -0.5],
                        max: [offset + 2.5, 0.5, 0.5],
                    },
                    casts_shadows: true,
                }],
            );
    }

    pub(super) fn render(&mut self, gpu: &GpuDevice) -> Vec<u8> {
        {
            let textures = self.app.world.resource::<TextureStore>();
            gpu.write_texture(
                acacia_gpu::api::TexelCopyTextureInfo {
                    texture: textures.texture(self.target.texture).unwrap(),
                    mip_level: 0,
                    origin: Default::default(),
                    aspect: acacia_gpu::api::TextureAspect::All,
                },
                &[255, 0, 255, 255].repeat((SIZE * SIZE) as usize),
                acacia_gpu::api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE * 4),
                    rows_per_image: Some(SIZE),
                },
                acacia_gpu::api::Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
            )
            .unwrap();
        }
        self.app.run_frame(FrameExecution::UpdateAndRender);
        self.app
            .world
            .resource::<acacia_render::RenderGraph>()
            .compile()
            .unwrap();
        let textures = self.app.world.resource::<TextureStore>();
        pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(self.target.texture).unwrap(),
            SIZE,
            SIZE,
        ))
    }

    pub(super) fn path(&mut self, path: i64) {
        let features = if path == 1 {
            vec![acacia_render::config::FeatureConfig {
                id: "acacia::light_clusters".to_string(),
                enabled: true,
                settings: acacia_binary::Table::new(),
            }]
        } else {
            Vec::new()
        };
        acacia_render::config::apply_authored_pipeline(
            &mut self.app.world,
            &acacia_render::config::PipelineConfig {
                asset_type: Some("AcaciaRendererAsset3D".into()),
                rendering_path: Some(path),
                isometric_angle: None,
                features,
            },
        )
        .unwrap();
    }
}

pub(super) fn pixel(pixels: &[u8], x: u32) -> [u8; 4] {
    let index = ((SIZE / 2 * SIZE + x) * 4) as usize;
    pixels[index..index + 4].try_into().unwrap()
}

pub(super) fn assert_colored_pixels(pixels: &[u8], positions: &[u32], channel: usize) {
    for &x in positions {
        let got = pixel(pixels, x);
        assert!(
            got[channel] > 64
                && (0..3).all(|other| {
                    other == channel || u16::from(got[channel]) > u16::from(got[other]) + 32
                }),
            "instance at {x}: {got:?}; middle row: {:?}",
            (0..SIZE)
                .filter_map(|column| {
                    let color = pixel(pixels, column);
                    (color[..3] != [0, 0, 0]).then_some((column, color))
                })
                .collect::<Vec<_>>()
        );
    }
}
