use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Vector3};
use std::f32::consts::FRAC_PI_2;

use acacia_app::{App, FrameExecution};
use acacia_gpu::GpuDevice;
use acacia_gpu::test_helpers::{gpu_test_graphics_config, try_init_gpu};
use acacia_light3d::{DirectionalLight3D, EnvironmentLighting, IblPrefilteredEnv};
use acacia_material::{AdvancedRenderingConfig, AdvancedRenderingPlugin, MaterialStore, PbrMaterial};
use acacia_render3d::{Decal, DecalChannels, MaterialId};
use acacia_rhi::GraphicsFeatures;
use glam::Quat;

use super::{BufferWrites, counting_device_with, frame_writes};
use crate::shader_scenes::mixed_camera_jobs::{Extra, world_space_app};

const FRAMES: usize = 8;
/// Frames before this one may still make the copies they write into: a
/// backend that does not report when the GPU is done with a buffer makes
/// every copy before it reuses one.
const STILL_FROM: usize = 4;

/// The deferred path with decals, and the shaders the image-based lighting
/// is built with.
const DEFERRED: Extra = Extra {
    registries: &[],
    setup: |app| {
        app.add_plugin(AdvancedRenderingPlugin::with_config(AdvancedRenderingConfig {
            decals: true,
            ..Default::default()
        }));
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
            Decal::default()
                .with_material(material.0.into())
                .with_priority(0)
                .with_layer_mask(acacia_app::RenderLayerMask::ALL)
                .with_channels(DecalChannels::ALL),
        );
        app.world.add_component(
            decal,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::new(x, 0.0, 10.5))
                .with_local_rotation(Quat::from_rotation_x(FRAC_PI_2).to_script())
                .with_local_scale(Vector3::new(8.0, 100.0, 8.0))
                .to_world(),
        );
    }
    let light = app.world.spawn();
    app.world.add_component(light, DirectionalLight3D::default());
    app.world.add_component(
        light,
        acacia_ecs::Transform3D::identity()
            .with_local_rotation(Quat::from_rotation_x(-FRAC_PI_2 / 2.0).to_script())
            .to_world(),
    );
    let prefiltered = IblPrefilteredEnv::new_empty(gpu).expect("make the prefiltered cube");
    let sh = gpu
        .create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("streaming sky SH"),
            contents: bytemuck::cast_slice(&[[0.0f32; 4]; 9]),
            usage: acacia_rhi::BufferUsages::UNIFORM,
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

#[test]
fn unchanged_lighting_bindings_and_cluster_parameters_write_nothing() {
    use acacia_gpu::{BindGroupStore, BufferStore};
    use acacia_material::{
        AcaciaLightClustersFeature, LightBuffer3D, LightingGroup, LightingSources, LightingVariant, ShadowMaps,
    };
    use acacia_render::engine::RhiRenderGraph;

    if try_init_gpu().is_none() {
        return;
    }
    let gpu = super::counting_device();
    let mut app = deferred_app(&gpu, false);
    app.run_frame(FrameExecution::UpdateAndRender);
    gpu.poll_wait().unwrap();
    let bindings = {
        let groups = app.world.resource::<BindGroupStore>();
        let buffers = app.world.resource::<BufferStore>();
        let lights = app.world.resource::<LightBuffer3D>();
        let lighting = app.world.resource::<LightingGroup>();
        let sources = LightingSources {
            lights: buffers.get(lights.buffer).unwrap(),
            clusters: None,
            shadows: ShadowMaps::default(),
            environment: None,
            occlusion: None,
            atmosphere_transmittance: Default::default(),
            diffusion_profiles: None,
            contact_mask: None,
            screen_reflections: None,
            probe_volumes: None,
            cloud_shadow: None,
            cookie_atlas: None,
            cookie_table: None,
        };
        [LightingVariant::Lights, LightingVariant::Unshadowed].map(|variant| {
            let bind = || {
                lighting.create_bind_group(&gpu, &groups, variant, &sources).unwrap();
            };
            bind();
            frame_writes(&gpu, 4, bind)
                .into_iter()
                .map(BufferWrites::total)
                .collect::<Vec<_>>()
        })
    };
    let mut frames = super::Frames {
        buffers: std::mem::take(&mut *app.world.resource_mut::<BufferStore>()),
        bind_groups: std::mem::take(&mut *app.world.resource_mut::<BindGroupStore>()),
        ..Default::default()
    };
    let feature = AcaciaLightClustersFeature::new();
    let mut draw = || {
        let mut graph = RhiRenderGraph::frame_scoped(64, 64);
        acacia_render::engine::run_feature_passes(&feature, &mut graph, &app.world);
        assert!(graph.try_set_output("light_cluster_params").is_ok());
        assert!(graph.try_set_output("light_clusters").is_ok());
        frames.execute(&gpu, &mut graph, &app.world);
    };
    draw();
    let clusters = frame_writes(&gpu, 4, draw)
        .into_iter()
        .map(BufferWrites::total)
        .collect::<Vec<_>>();
    assert_eq!(
        (bindings, clusters),
        ([vec![(0, 0); 4], vec![(0, 0); 4]], vec![(0, 0); 4]),
        "unchanged Lights, PBR and cluster parameters reuse their buffers"
    );
}

#[test]
fn rebuilt_clusters_retain_each_graphs_parameter_snapshot() {
    use acacia_gpu::{BindGroupStore, BufferStore};
    use acacia_material::{AcaciaLightClustersFeature, LightClusterParamsGpu};
    use acacia_render::engine::RhiRenderGraph;
    use std::sync::{Arc, Mutex};

    if try_init_gpu().is_none() {
        return;
    }
    let gpu = super::counting_device();
    let mut app = deferred_app(&gpu, false);
    app.run_frame(FrameExecution::UpdateAndRender);
    let mut frames = super::Frames {
        buffers: std::mem::take(&mut *app.world.resource_mut::<BufferStore>()),
        bind_groups: std::mem::take(&mut *app.world.resource_mut::<BindGroupStore>()),
        ..Default::default()
    };
    let feature = AcaciaLightClustersFeature::new();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let graphs = [64, 128].map(|width| {
        let mut graph = RhiRenderGraph::frame_scoped(width, 64);
        acacia_render::engine::run_feature_passes(&feature, &mut graph, &app.world);
        let captured = Arc::clone(&captured);
        graph.add_compute_pass("inspect_cluster_parameters", |b| {
            let id = b.read_buffer("light_cluster_params");
            b.set_compute_execute(move |_, res| {
                captured
                    .lock()
                    .unwrap()
                    .push(res.allocations.buffer(id, res.buffers).unwrap().clone());
            });
        });
        graph
    });
    for mut graph in graphs {
        frames.execute(&gpu, &mut graph, &app.world);
    }
    let captured = captured.lock().unwrap();
    for (buffer, expected) in captured.iter().zip([64, 128]) {
        let bytes =
            pollster::block_on(gpu.read_buffer(buffer, 0..std::mem::size_of::<LightClusterParamsGpu>() as u64, None))
                .unwrap();
        let params: LightClusterParamsGpu = bytemuck::pod_read_unaligned(&bytes);
        assert_eq!(
            params.viewport_width, expected,
            "building and executing another view preserves this graph's immutable parameters"
        );
    }
    assert_eq!(captured.len(), 2);
}
