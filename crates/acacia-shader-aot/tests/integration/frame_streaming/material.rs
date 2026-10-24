use std::f32::consts::FRAC_PI_2;

use acacia_app::{App, FrameExecution};
use acacia_core::AssetId;
use acacia_ecs::GlobalTransform3D;
use acacia_gpu::test_helpers::{gpu_test_graphics_config, try_init_gpu};
use acacia_gpu::{GpuDevice, GraphicsFeatures};
use acacia_light3d::{DirectionalLight3D, EnvironmentLighting, IblBrdfLut, IblPrefilteredEnv};
use acacia_material::{
    AdvancedRenderingConfig, AdvancedRenderingPlugin, MaterialStore, PbrMaterial,
};
use acacia_render3d::{Decal, DecalChannels, MaterialId};
use acacia_shader::ShaderVariantCache;
use glam::{Quat, Vec3};

use super::{counting_device_with, frame_writes, BufferWrites};
use crate::mixed_camera_jobs::{world_space_app, Extra};

const FRAMES: usize = 8;
/// Frames before this one may still make the copies they write into: a
/// backend that does not report when the GPU is done with a buffer makes
/// every copy before it reuses one.
const STILL_FROM: usize = 4;

/// The deferred path with decals, and the shaders the image-based lighting
/// is built with.
const DEFERRED: Extra = Extra {
    registries: &[(
        "acacia-light3d",
        acacia_light3d::shader_registry::VARIANT_SETS,
    )],
    setup: |app| {
        app.add_plugin(AdvancedRenderingPlugin::with_config(
            AdvancedRenderingConfig {
                decals: true,
                ..Default::default()
            },
        ));
    },
};

/// A device without multiview, so the shadow pass draws the cascades as
/// tiles of the shadow atlas, one view-projection per tile.
fn device_without_multiview() -> GpuDevice {
    let mut config = gpu_test_graphics_config();
    config
        .requirements
        .optional_features
        .remove(GraphicsFeatures::MULTIVIEW);
    counting_device_with(config)
}

/// The deferred box of a world space app. A `lit` one also has two decals
/// on it, a directional light casting its shadow, and image-based lighting.
fn deferred_app(gpu: &GpuDevice, lit: bool) -> App {
    let (mut app, _, _, _) = world_space_app(gpu, 1, PbrMaterial::default(), DEFERRED);
    if !lit {
        return app;
    }
    let material = MaterialId(AssetId::new());
    app.world
        .resource_mut::<MaterialStore>()
        .insert(material, PbrMaterial::default());
    for x in [-24.0, -8.0] {
        let decal = app.world.spawn();
        app.world.add_component(
            decal,
            Decal {
                material: material.0,
                priority: 0,
                layer_mask: u32::MAX,
                channels: DecalChannels::ALL,
            },
        );
        app.world.add_component(
            decal,
            GlobalTransform3D {
                position: Vec3::new(x, 0.0, 10.5),
                rotation: Quat::from_rotation_x(FRAC_PI_2),
                scale: Vec3::new(8.0, 100.0, 8.0),
            },
        );
    }
    let light = app.world.spawn();
    app.world
        .add_component(light, DirectionalLight3D::default());
    app.world.add_component(
        light,
        GlobalTransform3D {
            rotation: Quat::from_rotation_x(-FRAC_PI_2 / 2.0),
            ..Default::default()
        },
    );
    let shaders = app.world.resource::<ShaderVariantCache>().library().clone();
    let brdf = IblBrdfLut::new(gpu, &shaders).expect("build the BRDF table");
    app.world.insert_resource(brdf);
    let prefiltered = IblPrefilteredEnv::new_empty(gpu).expect("make the prefiltered cube");
    let sh = gpu
        .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("streaming sky SH"),
            contents: bytemuck::cast_slice(&[[0.0f32; 4]; 9]),
            usage: acacia_gpu::BufferUsages::UNIFORM,
        })
        .unwrap();
    app.world.insert_resource(EnvironmentLighting {
        cube: prefiltered,
        sh,
        version: 1,
    });
    app
}

/// The writes of the still frames of a [`deferred_app`].
fn still_frame_writes(gpu: &GpuDevice, lit: bool) -> Vec<BufferWrites> {
    let mut app = deferred_app(gpu, lit);
    let written = frame_writes(gpu, FRAMES, || {
        app.run_frame(FrameExecution::UpdateAndRender);
    });
    written[STILL_FROM..].to_vec()
}

#[test]
fn still_deferred_frames_write_no_decal_shadow_or_ibl_data() {
    if try_init_gpu().is_none() {
        return;
    }
    let gpu = device_without_multiview();
    let bare = still_frame_writes(&gpu, false);
    let lit = still_frame_writes(&gpu, true);
    // Each still frame of the lit app draws the same decals, shadow tiles and
    // image-based lighting as the frame before, so it writes no more than
    // the bare one.
    assert_eq!(lit, bare);
}
