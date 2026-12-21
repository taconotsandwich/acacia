use super::*;

use acacia_gpu::api;

fn check_scene_sky_teardown(gpu: &GpuDevice) {
    let mut invalid = rgba_face(1, 1);
    acacia_image::engine::texture_mips_mut(&mut invalid).push(acacia_image::ImageMip {
        width: 1,
        height: 1,
        data: vec![0; 4],
    });
    assert!(acacia_image::engine::texture_is_data_complete(&invalid));
    assert!(build_cubemap_texture(gpu, &mut TextureStore::new(), &[&invalid; 6]).is_none());

    for authored in [Some(AuthoredSkyCubemap(None)), None] {
        let mut textures = TextureStore::new();
        let cubemap = textures.create(
            gpu,
            &acacia_rhi::TextureDescriptor::new(
                acacia_rhi::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 6,
                },
                acacia_rhi::TextureDimension::D2,
                acacia_rhi::TextureFormat::Rgba8Unorm,
                acacia_rhi::TextureUsages::COPY_DST | acacia_rhi::TextureUsages::TEXTURE_BINDING,
            )
            .with_label("scene_sky_teardown_cubemap"),
        );
        assert!(textures.texture(cubemap).is_ok());
        let retained = textures.texture(cubemap).unwrap().clone();

        let mut world = World::new();
        world.insert_resource(textures);
        world.insert_resource(SkyboxLoadState {
            applied_for: Some(sky(1.0)),
            built_cubemap: Some(cubemap),
            ..Default::default()
        });
        world.insert_resource(Skybox {
            cubemap,
            enabled: true,
            rotation: 0.0,
            ..Default::default()
        });
        if let Some(authored) = authored {
            world.insert_resource(authored);
        }

        load_skybox_cubemap(&mut world);

        assert!(world.resource::<TextureStore>().texture(cubemap).is_err());
        let submission = gpu
            .write_texture(
                api::TexelCopyTextureInfo {
                    texture: &retained,
                    mip_level: 0,
                    origin: acacia_rhi::Origin3d::default(),
                    aspect: acacia_rhi::TextureAspect::All,
                },
                &[255, 0, 0, 255],
                acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                acacia_rhi::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            )
            .expect("a retained cubemap stays usable after its store handle is released");
        gpu.wait_for(submission).unwrap();
        let skybox = world.resource::<Skybox>();
        assert!(!skybox.enabled);
        assert_eq!(skybox.cubemap, GpuTextureId::PLACEHOLDER);
        drop(skybox);
        let state = world.resource::<SkyboxLoadState>();
        assert_eq!(state.applied_for, None);
        assert_eq!(state.built_cubemap, None);
        assert!(state.pending.is_none());
    }
}

#[test]
fn portable_scene_sky_teardown_releases_its_cubemap() {
    let Some(gpu) = acacia_gpu_test_support::gpu_or_skip(GpuDevice::new_with_backend_factory(
        None,
        &acacia_gpu_test_support::gpu_test_graphics_config(),
        "sky-loader-lifetime-wgpu",
        std::sync::Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
    )) else {
        return;
    };
    check_scene_sky_teardown(&gpu);
}

#[test]
fn scene_sky_teardown_releases_its_cubemap() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    check_scene_sky_teardown(&gpu);
}
