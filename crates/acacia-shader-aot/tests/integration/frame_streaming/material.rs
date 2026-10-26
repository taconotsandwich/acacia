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

#[test]
fn unchanged_lighting_bindings_and_cluster_parameters_write_nothing() {
    use acacia_gpu::{BindGroupStore, BufferStore};
    use acacia_material::{
        LightBuffer3D, LightClustersFeature, LightingGroup, LightingSources, LightingVariant,
        ShadowMaps,
    };
    use acacia_render::{RenderFeature, RenderGraph};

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
        };
        [LightingVariant::Lights, LightingVariant::Unshadowed].map(|variant| {
            let bind = || {
                lighting
                    .create_bind_group(&gpu, &groups, variant, &sources)
                    .unwrap();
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
    let feature = LightClustersFeature::new();
    let mut draw = || {
        let mut graph = RenderGraph::frame_scoped(64, 64);
        feature.build(&mut graph, &app.world);
        assert!(graph.try_set_output("light_cluster_params").is_ok());
        assert!(graph.try_set_output("light_clusters").is_ok());
        assert!(graph.try_set_output("light_cluster_indices").is_ok());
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
    use acacia_material::{LightClusterParamsGpu, LightClustersFeature};
    use acacia_render::{RenderFeature, RenderGraph};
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
    let feature = LightClustersFeature::new();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let graphs = [64, 128].map(|width| {
        let mut graph = RenderGraph::frame_scoped(width, 64);
        feature.build(&mut graph, &app.world);
        let captured = Arc::clone(&captured);
        graph.add_compute_pass("inspect_cluster_parameters", |b| {
            b.read_buffer("light_cluster_params");
            b.set_compute_execute(move |_, res| {
                let id = res.resource_names["light_cluster_params"];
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
        let bytes = pollster::block_on(gpu.read_buffer(
            buffer,
            0..std::mem::size_of::<LightClusterParamsGpu>() as u64,
            None,
        ))
        .unwrap();
        let params: LightClusterParamsGpu = bytemuck::pod_read_unaligned(&bytes);
        assert_eq!(
            params.viewport_width, expected,
            "building and executing another view preserves this graph's immutable parameters"
        );
    }
    assert_eq!(captured.len(), 2);
}
