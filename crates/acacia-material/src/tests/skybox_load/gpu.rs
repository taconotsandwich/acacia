use super::*;

use acacia_gpu::api;

fn check_scene_sky_teardown(gpu: &GpuDevice) {
    let mut invalid = rgba_face(1, 1);
    invalid.mips.push(acacia_image::ImageMip {
        width: 1,
        height: 1,
        data: vec![0; 4],
    });
    assert!(invalid.is_data_complete());
    assert!(build_cubemap_texture(gpu, &mut TextureStore::new(), &[&invalid; 6]).is_none());

    for authored in [Some(AuthoredSkyCubemap(None)), None] {
        let mut textures = TextureStore::new();
        let cubemap = textures.create(
            gpu,
            &acacia_gpu::TextureDescriptor {
                label: "scene_sky_teardown_cubemap",
                size: api::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 6,
                },
                format: api::TextureFormat::Rgba8Unorm,
                usage: api::TextureUsages::COPY_DST | api::TextureUsages::TEXTURE_BINDING,
                mip_level_count: 1,
                sample_count: 1,
                dimension: api::TextureDimension::D2,
            },
        );
        assert!(textures.texture(cubemap).is_ok());
        let retained = textures.texture(cubemap).unwrap().clone();

        let mut world = World::new();
        world.insert_resource(textures);
        world.insert_resource(IblPrefilteredEnv::new_empty(gpu).unwrap());
        world.insert_resource(IblDiffuseIrradiance::new_empty(gpu).unwrap());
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
        world.insert_resource(IblBuildState {
            built_for: Some(cubemap),
            build_count: 3,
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
                    origin: api::Origin3d::default(),
                    aspect: api::TextureAspect::All,
                },
                &[255, 0, 0, 255],
                api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                api::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            )
            .expect("a retained cubemap stays usable after its store handle is released");
        gpu.wait_for(submission).unwrap();
        let skybox = world.resource::<Skybox>();
        assert!(!skybox.enabled);
        assert_eq!(skybox.cubemap, TextureHandle::PLACEHOLDER);
        drop(skybox);
        assert!(world.get_resource::<IblPrefilteredEnv>().is_none());
        assert!(world.get_resource::<IblDiffuseIrradiance>().is_none());
        let ibl = world.resource::<IblBuildState>();
        assert_eq!(ibl.built_for, None);
        assert_eq!(ibl.build_count, 3);
        drop(ibl);
        let state = world.resource::<SkyboxLoadState>();
        assert_eq!(state.applied_for, None);
        assert_eq!(state.built_cubemap, None);
        assert!(state.pending.is_none());
    }
}

#[test]
fn portable_scene_sky_teardown_releases_its_cubemap_and_derived_lighting() {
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
fn scene_sky_teardown_releases_its_cubemap_and_derived_lighting() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    check_scene_sky_teardown(&gpu);
}
