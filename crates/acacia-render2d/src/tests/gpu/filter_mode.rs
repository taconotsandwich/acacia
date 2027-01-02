use super::*;
use acacia_core::{FilterMode, Vector2};

pub(super) fn block_on_gpu<F: std::future::Future>(gpu: &GpuDevice, future: F) -> F::Output {
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(output) => return output,
            std::task::Poll::Pending => {
                gpu.poll().expect("poll GPU device");
                std::thread::yield_now();
            }
        }
    }
}

pub(super) fn upload_rgba8_atlas(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
    texels: &[u8],
    filter_mode: acacia_core::FilterMode,
) -> Handle<TextureAtlas> {
    assert_eq!(texels.len(), (width * height * 4) as usize);
    let handle = textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("render2d.gpu_test.filter_atlas"),
    );
    textures
        .write(
            gpu,
            handle,
            texels,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .expect("write atlas texels");
    loaded(
        AssetId::new(),
        TextureAtlas {
            gpu_texture: Some(handle),
            width,
            height,
            filter_mode,
            alpha_mode: SpriteAlphaEncoding::Straight,
            ..Default::default()
        },
    )
}

pub(super) fn render_sprites_rgba8(
    world: &mut World,
    gpu: &GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
    allow_bindless: bool,
) -> Vec<u8> {
    use crate::camera2d::{Camera2D, ScreenSize};
    use crate::units::PixelsPerUnit;
    use acacia_render::target_settings::RenderTargetSettings;
    use acacia_render::{FRAME_TARGET_GRAPH_OUTPUT, FrameTarget};

    world.insert_resource(gpu.clone());
    world.insert_resource(ScreenSize::new(width, height));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(ShaderVariantCache::new(Arc::clone(shaders)));
    world.insert_resource(RenderTargetSettings::default());

    if world.get_resource::<SpriteRenderResources>().is_none() {
        let mut resources = SpriteRenderResources::new(gpu, shaders, TextureFormat::Rgba8UnormSrgb, textures)
            .expect("build sprite render resources");
        if allow_bindless {
            assert!(
                resources.bindless_atlas_bgl.is_some(),
                "device must support bindless texture arrays for the bindless filter test"
            );
        } else {
            resources.bindless_atlas_capacity = 0;
        }
        world.insert_resource(resources);
    }

    let target_handle = textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("render2d.gpu_test.filter_target"),
    );
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        target_handle,
        width,
        height,
        TextureFormat::Rgba8UnormSrgb,
    ));

    if crate::camera_selection::active_camera_2d(world).is_none() {
        let cam = world.spawn();
        world.add_component(cam, Camera2D::default());
        world.add_component(cam, WorldTransform2D::default());
    }

    crate::view_uniform::prepare_sprite_view_uniform_system(world);
    crate::frame_prep::prepare_sprite_frame_system(world);

    let mut graph = RhiRenderGraph::new(width, height);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, target_handle);
    acacia_render::engine::run_feature_passes(&crate::AcaciaSpritesFeature::default(), &mut graph, world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let mut buffers = BufferStore::new();
    let pipeline_cache = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            textures,
            &mut buffers,
            &pipeline_cache,
            &bind_groups,
            &samplers,
            world,
        )
        .expect("execute sprite render pass");

    block_on_gpu(
        gpu,
        acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(target_handle).expect("target texture"),
            width,
            height,
        ),
    )
}

fn assert_linear_and_nearest_same_frame(allow_bindless: bool) {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();
    let mut textures = TextureStore::new();
    let mut world = sprite_world();
    world.register_component::<crate::camera2d::Camera2D>("Camera2D");

    let two_texels = [0u8, 0, 0, 255, 255, 255, 255, 255];
    let linear_atlas = upload_rgba8_atlas(&gpu, &mut textures, 2, 1, &two_texels, acacia_core::FilterMode::Linear);
    let nearest_atlas = upload_rgba8_atlas(&gpu, &mut textures, 2, 1, &two_texels, acacia_core::FilterMode::Nearest);

    let linear_sprite = loaded(
        AssetId::new(),
        crate::engine::sprite_from_atlas(
            linear_atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::new(2.0, 1.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    );
    let nearest_sprite = loaded(
        AssetId::new(),
        crate::engine::sprite_from_atlas(
            nearest_atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::new(2.0, 1.0)),
            Vec2::splat(0.5),
            1.0,
        ),
    );

    let left = world.spawn();
    world.add_component(left, crate::engine::sprite_renderer_from_handle(linear_sprite));
    world.add_component(
        left,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(-8.0, 0.0))
            .with_local_scale(Vector2::new(8.0, 16.0))
            .to_world(),
    );

    let right = world.spawn();
    world.add_component(right, crate::engine::sprite_renderer_from_handle(nearest_sprite));
    world.add_component(
        right,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(8.0, 0.0))
            .with_local_scale(Vector2::new(8.0, 16.0))
            .to_world(),
    );

    let pixels = render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 32, 16, allow_bindless);
    let pixel = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * 32 + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    let linear_left_mid = pixel(6, 8);
    let linear_right_mid = pixel(9, 8);
    assert!(
        linear_left_mid[0] > 20 && linear_left_mid[0] < 235,
        "linear atlas interior at x=6 should interpolate between black and white, got {linear_left_mid:?}"
    );
    assert!(
        linear_right_mid[0] > linear_left_mid[0] && linear_right_mid[0] < 245,
        "linear atlas interior at x=9 should interpolate strictly brighter than x=6, got {linear_right_mid:?}"
    );

    assert_eq!(
        pixel(22, 8),
        [0, 0, 0, 255],
        "nearest atlas left half at x=22 must stay sharp black"
    );
    assert_eq!(
        pixel(25, 8),
        [255, 255, 255, 255],
        "nearest atlas right half at x=25 must stay sharp white"
    );
}

#[test]
fn magnified_linear_and_nearest_atlases_in_same_frame_bindless() {
    assert_linear_and_nearest_same_frame(true);
}

#[test]
fn magnified_linear_and_nearest_atlases_in_same_frame_without_bindless() {
    assert_linear_and_nearest_same_frame(false);
}

#[test]
fn magnified_linear_sprite_clamps_against_contrasting_neighbour_without_bleeding() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();
    for allow_bindless in [true, false] {
        let mut textures = TextureStore::new();
        let mut world = sprite_world();
        world.register_component::<crate::camera2d::Camera2D>("Camera2D");

        // 4x2 linear atlas: left 2x2 sprite has black top row and blue bottom
        // row; right 2x2 neighbour is solid bright green with no gutter.
        let texels: [u8; 4 * 2 * 4] = [
            0, 0, 0, 255, 0, 0, 0, 255, 0, 255, 0, 255, 0, 255, 0, 255, //
            0, 0, 255, 255, 0, 0, 255, 255, 0, 255, 0, 255, 0, 255, 0, 255,
        ];
        let atlas = upload_rgba8_atlas(&gpu, &mut textures, 4, 2, &texels, acacia_core::FilterMode::Linear);
        let sprite = loaded(
            AssetId::new(),
            crate::engine::sprite_from_atlas(
                atlas,
                Rect::from_min_max(Vector2::ZERO, Vector2::new(2.0, 2.0)),
                Vec2::splat(0.5),
                1.0,
            ),
        );
        let entity = world.spawn();
        world.add_component(entity, crate::engine::sprite_renderer_from_handle(sprite));
        world.add_component(
            entity,
            acacia_ecs::Transform2D::identity()
                .with_local_scale(Vector2::splat(8.0))
                .to_world(),
        );

        let pixels = render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
        let pixel = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 16 + x) * 4) as usize;
            [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
        };

        for y in 0..16 {
            for x in 0..16 {
                let p = pixel(x, y);
                assert_eq!(
                    p[1], 0,
                    "bindless={allow_bindless}: green neighbour bled into pixel ({x}, {y}): {p:?}"
                );
            }
        }
        let mid = pixel(15, 6);
        assert!(
            mid[2] > 20 && mid[2] < 235,
            "bindless={allow_bindless}: linear sprite vertical interior at (15, 6) should interpolate blue, got {mid:?}"
        );
    }
}

#[test]
fn filter_only_atlas_reimport_updates_existing_table_rows_and_bind_groups() {
    use crate::atlas_loader::TextureAtlasLoader;
    use crate::atlas_upload::SpriteAtlasTextures;
    use crate::sprite_asset::StoredTextureAtlas;
    use acacia_loader::AssetServer;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    for allow_bindless in [true, false] {
        let mut textures = TextureStore::new();
        let mut world = sprite_world();
        world.register_component::<crate::camera2d::Camera2D>("Camera2D");

        let atlas_id = AssetId::new();
        let image_id = AssetId::new();
        let gpu_tex = textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: 2,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8UnormSrgb,
                TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            )
            .with_label("render2d.gpu_test.reimport_atlas"),
        );
        textures
            .write(
                &gpu,
                gpu_tex,
                &[0u8, 0, 0, 255, 255, 255, 255, 255],
                acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(8),
                    rows_per_image: Some(1),
                },
                Extent3d {
                    width: 2,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            )
            .expect("write reimport atlas texels");

        let mut atlas_textures = SpriteAtlasTextures::new();
        atlas_textures.insert(atlas_id, gpu_tex);
        world.insert_resource(atlas_textures);

        let mut server = AssetServer::new();
        server.register_loader(TextureAtlasLoader);
        server.register_loader(acacia_image::ImageLoader);
        let mut catalog = acacia_loader::DevelopmentCatalog::new();
        catalog.register(image_id, "acacia.image.texture", "reimport.atex", Some("reimport.png"));
        server.add_catalog(catalog);
        let mut atex = b"ATEX".to_vec();
        for value in [
            acacia_image::ATEX_VERSION,
            2,
            1,
            acacia_image::ImageFormat::Rgba8.stable_id(),
            1,
            8,
        ] {
            atex.extend_from_slice(&value.to_le_bytes());
        }
        atex.extend_from_slice(&[0u8, 0, 0, 255, 255, 255, 255, 255]);
        let _image = server.load_from_bytes::<acacia_image::Texture>(image_id, &atex);
        let encode_atlas = |filter_mode| {
            let stored = StoredTextureAtlas {
                texture: image_id,
                width: 2,
                height: 1,
                key: "reimport".into(),
                sprites: Vec::new(),
                filter_mode,
                alpha_mode: SpriteAlphaEncoding::Straight,
            };
            acacia_binary::binary_value::encode(&acacia_binary::to_value(stored).unwrap()).unwrap()
        };
        let atlas_handle =
            server.load_from_bytes::<TextureAtlas>(atlas_id, &encode_atlas(acacia_core::FilterMode::Nearest));
        server.process_dependencies();
        assert_eq!(
            atlas_handle.get().unwrap().filter_mode(),
            acacia_core::FilterMode::Nearest
        );
        world.insert_resource(server);

        let sprite = loaded(
            AssetId::new(),
            crate::engine::sprite_from_atlas(
                Handle::new(atlas_id),
                Rect::from_min_max(Vector2::ZERO, Vector2::new(2.0, 1.0)),
                Vec2::splat(0.5),
                1.0,
            ),
        );
        let entity = world.spawn();
        world.add_component(entity, crate::engine::sprite_renderer_from_handle(sprite));
        world.add_component(
            entity,
            acacia_ecs::Transform2D::identity()
                .with_local_scale(Vector2::new(8.0, 16.0))
                .to_world(),
        );

        let before = render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
        let idx = ((8 * 16 + 6) * 4) as usize;
        assert_eq!(
            &before[idx..idx + 4],
            &[0, 0, 0, 255],
            "bindless={allow_bindless}: initial Nearest import must sample sharp black at x=6"
        );

        let mut reloaded = (*atlas_handle.get().unwrap()).clone();
        reloaded.filter_mode = acacia_core::FilterMode::Linear;
        assert!(acacia_loader::engine::handle_reload_with(&atlas_handle, reloaded));

        let after = render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
        let r = after[idx];
        assert!(
            r > 20 && r < 235,
            "bindless={allow_bindless}: filter-only re-import to Linear must update row and bind group, got {:?}",
            &after[idx..idx + 4]
        );
    }
}

#[cfg(feature = "lighting-2d")]
#[test]
fn lit_sprite_normal_map_follows_atlas_filter_mode() {
    use crate::frame_prep::SpriteNormalMapBindings;
    use crate::pipeline::SPRITE_NORMAL_FORMAT;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    for allow_bindless in [true, false] {
        let mut textures = TextureStore::new();
        let mut resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8Unorm, &mut textures)
            .expect("build lit sprite render resources");
        if allow_bindless {
            assert!(
                resources.bindless_atlas_bgl.is_some() && resources.bindless_normal_bgl.is_some(),
                "device must support bindless atlas and normal arrays"
            );
        } else {
            resources.bindless_atlas_capacity = 0;
            resources.bindless_normal_capacity = 0;
        }
        let pipelines = resources
            .pipelines(
                &gpu,
                Some(&shaders),
                TextureFormat::Rgba8Unorm,
                1,
                None,
                SpriteTargetSpace::Linear,
            )
            .expect("lit sprite pipelines");

        let normal_tex = textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: 2,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8Unorm,
                TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            )
            .with_label("render2d.gpu_test.normal_map"),
        );
        textures
            .write(
                &gpu,
                normal_tex,
                &[0u8, 128, 128, 255, 128, 128, 255, 255],
                acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(8),
                    rows_per_image: Some(1),
                },
                Extent3d {
                    width: 2,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            )
            .expect("write normal map texels");
        let normal_id = AssetId::new();

        let white_two = [255u8; 8];
        let linear_atlas = upload_rgba8_atlas(&gpu, &mut textures, 2, 1, &white_two, acacia_core::FilterMode::Linear);
        let nearest_atlas = upload_rgba8_atlas(&gpu, &mut textures, 2, 1, &white_two, acacia_core::FilterMode::Nearest);

        let make_lit_sprite = |atlas: Handle<TextureAtlas>| {
            let mut s = crate::engine::sprite_from_atlas(
                atlas,
                Rect::from_min_max(Vector2::ZERO, Vector2::new(2.0, 1.0)),
                Vec2::splat(0.5),
                1.0,
            );
            s.normal_map = Some(Handle::new(normal_id));
            loaded(AssetId::new(), s)
        };

        let mut world = sprite_world();
        world.register_component::<crate::camera2d::Camera2D>("Camera2D");
        let mut normal_bindings = SpriteNormalMapBindings::new();
        normal_bindings.insert(normal_id, normal_tex);
        world.insert_resource(normal_bindings);

        let left = world.spawn();
        world.add_component(
            left,
            crate::engine::sprite_renderer_from_handle(make_lit_sprite(linear_atlas)),
        );
        world.add_component(
            left,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(-8.0, 0.0))
                .with_local_scale(Vector2::new(8.0, 16.0))
                .to_world(),
        );
        let right = world.spawn();
        world.add_component(
            right,
            crate::engine::sprite_renderer_from_handle(make_lit_sprite(nearest_atlas)),
        );
        world.add_component(
            right,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(8.0, 0.0))
                .with_local_scale(Vector2::new(8.0, 16.0))
                .to_world(),
        );

        let cam = world.spawn();
        world.add_component(cam, crate::camera2d::Camera2D::default());
        world.add_component(cam, WorldTransform2D::default());

        world.insert_resource(gpu.clone());
        world.insert_resource(crate::camera2d::ScreenSize::new(32, 16));
        world.insert_resource(crate::units::PixelsPerUnit::new(1.0));
        world.insert_resource(resources);
        crate::view_uniform::prepare_sprite_view_uniform_system(&mut world);
        crate::frame_prep::prepare_sprite_frame_system(&mut world);

        let color_target = textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: 32,
                    height: 16,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8Unorm,
                TextureUsages::RENDER_ATTACHMENT,
            )
            .with_label("render2d.gpu_test.lit_color"),
        );
        let normal_target = textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: 32,
                    height: 16,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                SPRITE_NORMAL_FORMAT,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("render2d.gpu_test.lit_normal"),
        );

        let sprite_count = world.resource::<SpriteGpuTable>().high_water() as u32;
        let params = SpriteCullParams {
            cull_bounds: 0,
            culling_mask: u32::MAX,
            sprite_count,
            use_first_instance: 1,
            ..Default::default()
        };

        let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("render2d.gpu_test.lit_filter"),
        });
        if allow_bindless {
            let table = world.resource::<SpriteGpuTable>();
            let res = world.resource::<SpriteRenderResources>();
            let culler_res = world.resource::<SpriteGpuCullerResource>();
            let mut culler = culler_res.lock();
            {
                let mut cpass = encoder.begin_compute_pass(&acacia_gpu::api::ComputePassDescriptor {
                    label: Some("render2d.gpu_test.lit_cull"),
                    timestamp_writes: None,
                });
                culler
                    .prepare_and_encode(
                        &gpu,
                        &res,
                        table.gpu_buffer().expect("gpu sprite table buffer"),
                        table.gpu_buffer_generation(),
                        &mut cpass,
                        params,
                        &[],
                    )
                    .expect("encode lit cull");
            }
            let atlas_idx = world.resource::<SpriteAtlasIndex>();
            let normal_idx = world.resource::<SpriteNormalIndex>();
            let buffers = culler
                .draw_buffers(&gpu, &res, &textures, &atlas_idx, &normal_idx, true, true)
                .expect("build lit draw buffers")
                .expect("lit draw buffers present");
            drop(culler);

            let color_view = textures.view(color_target).unwrap();
            let normal_view = textures.view(normal_target).unwrap();
            let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("render2d.gpu_test.lit_pass_bindless"),
                color_attachments: &[
                    Some(RenderPassColorAttachment {
                        view: color_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: AttachmentOps {
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    }),
                    Some(RenderPassColorAttachment {
                        view: normal_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: AttachmentOps {
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    }),
                ],
                ..Default::default()
            });
            sprite_batch::submit_gpu_sprite_slice(
                &world, &mut rpass, &gpu, &textures, &res, &pipelines, &buffers, true, None, true, 0,
            );
        } else {
            let res = world.resource::<SpriteRenderResources>();
            let view = PreparedGpuView {
                gpu_indirect_ok: false,
                use_bindless: false,
                params,
                ..Default::default()
            };
            let color_view = textures.view(color_target).unwrap();
            let normal_view = textures.view(normal_target).unwrap();
            let mut rpass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("render2d.gpu_test.lit_pass_fallback"),
                color_attachments: &[
                    Some(RenderPassColorAttachment {
                        view: color_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: AttachmentOps {
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    }),
                    Some(RenderPassColorAttachment {
                        view: normal_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: AttachmentOps {
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    }),
                ],
                ..Default::default()
            });
            sprite_batch::submit_table_fallback(
                &world,
                &mut rpass,
                &gpu,
                &textures,
                &res,
                &pipelines,
                &view,
                &[],
                true,
                |_, _| {},
            );
        }

        let staging = gpu
            .create_buffer(&acacia_rhi::BufferDescriptor::labeled(
                "render2d.gpu_test.lit_normal_readback",
                256 * 16,
                acacia_rhi::BufferUsages::MAP_READ | acacia_rhi::BufferUsages::COPY_DST,
            ))
            .expect("create normal readback buffer");
        encoder.copy_texture_to_buffer(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: textures.texture(normal_target).unwrap(),
                mip_level: 0,
                origin: acacia_rhi::Origin3d::default(),
                aspect: acacia_rhi::TextureAspect::All,
            },
            acacia_gpu::api::TexelCopyBufferInfo {
                buffer: &staging,
                layout: acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(256),
                    rows_per_image: Some(16),
                },
            },
            Extent3d {
                width: 32,
                height: 16,
                depth_or_array_layers: 1,
            },
        );
        gpu.submit(encoder.finish()).expect("submit lit normal pass");
        let raw = block_on_gpu(&gpu, gpu.read_buffer(&staging, 0..(256 * 16), None)).expect("read normal buffer");
        let normal_x = |x: u32, y: u32| -> f32 {
            let i = ((y * 32 + x) * 8) as usize;
            half::f16::from_le_bytes([raw[i], raw[i + 1]]).to_f32()
        };

        let linear_nx_left = normal_x(6, 8);
        let linear_nx_right = normal_x(9, 8);
        assert!(
            linear_nx_left > -0.96 && linear_nx_left < -0.75,
            "bindless={allow_bindless}: linear normal map at x=6 should rotate from -X toward +Z, got {linear_nx_left}"
        );
        assert!(
            linear_nx_right > -0.65 && linear_nx_right < -0.20,
            "bindless={allow_bindless}: linear normal map at x=9 should rotate further toward +Z, got {linear_nx_right}"
        );
        assert!(
            normal_x(22, 8) < -0.98,
            "bindless={allow_bindless}: nearest normal map left half at x=22 must stay sharp -X, got {}",
            normal_x(22, 8)
        );
        assert!(
            normal_x(25, 8).abs() < 0.02,
            "bindless={allow_bindless}: nearest normal map right half at x=25 must stay sharp +Z (nx=0), got {}",
            normal_x(25, 8)
        );
    }
}

#[test]
fn per_renderer_filter_mode_overrides_shared_atlas_in_bindless_and_fallback() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    for allow_bindless in [true, false] {
        // Case 1: ONE Linear atlas; left inherits Atlas (Linear), right forces Nearest.
        {
            let mut textures = TextureStore::new();
            let mut world = sprite_world();
            world.register_component::<crate::camera2d::Camera2D>("Camera2D");
            let two_texels = [0u8, 0, 0, 255, 255, 255, 255, 255];
            let linear_atlas =
                upload_rgba8_atlas(&gpu, &mut textures, 2, 1, &two_texels, acacia_core::FilterMode::Linear);
            let sprite = loaded(
                AssetId::new(),
                crate::engine::sprite_from_atlas(
                    linear_atlas,
                    Rect::from_min_max(Vector2::ZERO, Vector2::new(2.0, 1.0)),
                    Vec2::splat(0.5),
                    1.0,
                ),
            );
            let left = world.spawn();
            world.add_component(
                left,
                crate::engine::sprite_renderer_from_handle(sprite.clone()).with_filter_mode(None),
            );
            world.add_component(
                left,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(-8.0, 0.0))
                    .with_local_scale(Vector2::new(8.0, 16.0))
                    .to_world(),
            );
            let right = world.spawn();
            world.add_component(
                right,
                crate::engine::sprite_renderer_from_handle(sprite).with_filter_mode(Some(FilterMode::Nearest)),
            );
            world.add_component(
                right,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(8.0, 0.0))
                    .with_local_scale(Vector2::new(8.0, 16.0))
                    .to_world(),
            );

            let pixels = render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 32, 16, allow_bindless);
            let px = |x: u32, y: u32| -> [u8; 4] {
                let i = ((y * 32 + x) * 4) as usize;
                [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
            };
            assert!(
                px(6, 8)[0] > 20 && px(6, 8)[0] < 235,
                "bindless={allow_bindless}: Atlas-inherited Linear sprite at x=6 must interpolate, got {:?}",
                px(6, 8)
            );
            assert_eq!(
                px(22, 8),
                [0, 0, 0, 255],
                "bindless={allow_bindless}: Nearest override left half at x=22 must stay sharp black"
            );
            assert_eq!(
                px(25, 8),
                [255, 255, 255, 255],
                "bindless={allow_bindless}: Nearest override right half at x=25 must stay sharp white"
            );
        }

        // Case 2: ONE Nearest atlas; single sprite forces Linear (exercises non-bindless uniform override too!).
        {
            let mut textures = TextureStore::new();
            let mut world = sprite_world();
            world.register_component::<crate::camera2d::Camera2D>("Camera2D");
            let two_texels = [0u8, 0, 0, 255, 255, 255, 255, 255];
            let nearest_atlas =
                upload_rgba8_atlas(&gpu, &mut textures, 2, 1, &two_texels, acacia_core::FilterMode::Nearest);
            let sprite = loaded(
                AssetId::new(),
                crate::engine::sprite_from_atlas(
                    nearest_atlas,
                    Rect::from_min_max(Vector2::ZERO, Vector2::new(2.0, 1.0)),
                    Vec2::splat(0.5),
                    1.0,
                ),
            );
            let e = world.spawn();
            world.add_component(
                e,
                crate::engine::sprite_renderer_from_handle(sprite).with_filter_mode(Some(FilterMode::Linear)),
            );
            world.add_component(
                e,
                acacia_ecs::Transform2D::identity()
                    .with_local_scale(Vector2::new(8.0, 16.0))
                    .to_world(),
            );
            let pixels = render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, allow_bindless);
            let px = |x: u32, y: u32| -> [u8; 4] {
                let i = ((y * 16 + x) * 4) as usize;
                [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
            };
            assert!(
                px(6, 8)[0] > 20 && px(6, 8)[0] < 235,
                "bindless={allow_bindless}: Linear override on Nearest atlas at x=6 must interpolate, got {:?}",
                px(6, 8)
            );
        }
    }
}

#[test]
fn tiled_sprite_repeats_and_crops_partial_edges_without_atlas_bleed() {
    use crate::renderer::SpriteDrawMode;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    // 4x2 atlas: left 2x2 sprite = [[RED, BLUE], [GREEN, YELLOW]], right 2x2 neighbour = MAGENTA.
    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];
    const YELLOW: [u8; 4] = [255, 255, 0, 255];
    const MAGENTA: [u8; 4] = [255, 0, 255, 255];
    let mut texels = Vec::with_capacity(4 * 2 * 4);
    for c in [RED, BLUE, MAGENTA, MAGENTA, GREEN, YELLOW, MAGENTA, MAGENTA] {
        texels.extend_from_slice(&c);
    }

    let mut textures = TextureStore::new();
    let atlas = upload_rgba8_atlas(&gpu, &mut textures, 4, 2, &texels, acacia_core::FilterMode::Nearest);
    let sprite = loaded(
        AssetId::new(),
        crate::engine::sprite_from_atlas(
            atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::new(2.0, 2.0)),
            Vec2::ZERO,
            1.0,
        ),
    );

    let mut world = sprite_world();
    world.register_component::<crate::camera2d::Camera2D>("Camera2D");
    let e = world.spawn();
    // Bottom-left anchored at world (-4, -2), target size = (5, 3) -> screen x in [4..9), y in [7..10):
    // screen y=9 is bottom row of tile 0, y=8 is top row of tile 0, y=7 is bottom row of partial tile 1.
    world.add_component(
        e,
        crate::engine::sprite_renderer_from_handle(sprite)
            .with_draw_mode(SpriteDrawMode::Tiled)
            .with_size(Vector2::new(5.0, 3.0))
            .unwrap(),
    );
    world.add_component(
        e,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(-4.0, -2.0))
            .to_world(),
    );

    let pixels = render_sprites_rgba8(&mut world, &gpu, &shaders, &mut textures, 16, 16, true);
    let px = |x: u32, y: u32| -> [u8; 4] {
        let i = ((y * 16 + x) * 4) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    };

    // Full bottom row (screen y=9): repeats [GREEN, YELLOW, GREEN, YELLOW, GREEN] across x=4..9.
    assert_eq!(px(4, 9), GREEN, "tile (0,0) bottom-left must be GREEN");
    assert_eq!(px(5, 9), YELLOW, "tile (0,0) bottom-right must be YELLOW");
    assert_eq!(px(6, 9), GREEN, "tile (1,0) bottom-left must be GREEN");
    assert_eq!(px(7, 9), YELLOW, "tile (1,0) bottom-right must be YELLOW");
    assert_eq!(
        px(8, 9),
        GREEN,
        "partial right tile (2,0) bottom-left must be GREEN (cropped, no bleed)"
    );

    // Full top row of tile 0 (screen y=8): repeats [RED, BLUE, RED, BLUE, RED] across x=4..9.
    assert_eq!(px(4, 8), RED);
    assert_eq!(px(5, 8), BLUE);
    assert_eq!(px(6, 8), RED);
    assert_eq!(px(7, 8), BLUE);
    assert_eq!(px(8, 8), RED);

    // Partial top tile row (screen y=7): starts from bottom row of sprite [GREEN, YELLOW, GREEN, YELLOW, GREEN].
    assert_eq!(px(4, 7), GREEN, "partial top tile (0,1) must show bottom row GREEN");
    assert_eq!(px(5, 7), YELLOW, "partial top tile (0,1) must show bottom row YELLOW");
    assert_eq!(px(8, 7), GREEN, "partial top-right corner tile (2,1) must show GREEN");

    // Neighbouring magenta texel must never bleed into any rendered pixel.
    for y in 0..16 {
        for x in 0..16 {
            assert_ne!(px(x, y), MAGENTA, "magenta neighbour bled at ({x}, {y})");
        }
    }
}
