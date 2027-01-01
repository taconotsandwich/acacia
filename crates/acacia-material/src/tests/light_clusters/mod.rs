use super::*;
use acacia_ecs::WorldTransform3D;
use acacia_render::CurrentRenderCamera;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use acacia_render::feature::RenderingPath;
use acacia_render3d::{Camera3D, CameraLens, ProjectionType};

#[test]
fn config_is_sanitized() {
    let feature = AcaciaLightClustersFeature::with_config(LightClustersConfig {
        tile_size: 0,
        cluster_count_z: 0,
        max_lights_per_cluster: 0,
    });
    assert_eq!(feature.config().tile_size, 1);
    assert_eq!(feature.config().cluster_count_z, 1);
    assert_eq!(feature.config().max_lights_per_cluster, 1);
}

#[test]
fn feature_metadata() {
    let feature = AcaciaLightClustersFeature::new();
    assert_eq!(feature.id(), "acacia::light_clusters");
    assert!(feature.clusters_lights());
    assert_eq!(feature.requires(), vec![PipelineSlot::Buffer("light_buffer".into())]);
    assert!(
        feature
            .produces()
            .contains(&PipelineSlot::Buffer("light_clusters".into()))
    );
    for path in [
        RenderingPath::Forward,
        RenderingPath::ForwardPlus,
        RenderingPath::Deferred,
    ] {
        assert!(feature.rendering_paths().contains(path), "{path:?}");
        assert!(feature.required_by().contains(path), "{path:?}");
    }
}

#[test]
fn clusters_span_the_render_cameras_clip_planes() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let spawn_camera = |world: &mut World, priority: i32, near: f32, far: f32| {
        let entity = world.spawn();
        world.add_component(
            entity,
            Camera3D::default()
                .with_projection_type(ProjectionType::Perspective)
                .with_aspect(1.0)
                .unwrap()
                .with_lens(
                    CameraLens::default()
                        .with_field_of_view(1.0)
                        .with_near_clip(near)
                        .with_far_clip(far),
                )
                .unwrap()
                .with_priority(priority),
        );
        world.add_component(entity, WorldTransform3D::identity());
        entity
    };
    spawn_camera(&mut world, 10, 0.1, 1000.0);
    let drawn = spawn_camera(&mut world, 0, 0.5, 5000.0);
    world.insert_resource(CurrentRenderCamera {
        entity: Some(drawn),
        is_main: false,
        target_texture: None,
        kind: Some(acacia_render::CameraSourceKind::Camera3D),
        culling_mask: u32::MAX,
    });

    let params = AcaciaLightClustersFeature::new().cluster_params(64, 32, &world);

    assert_eq!((params.near_plane, params.far_plane), (0.5, 5000.0));
    assert_eq!((params.tile_count_x, params.tile_count_y), (4, 2));
}

#[test]
fn build_creates_cluster_buffers() {
    let feature = AcaciaLightClustersFeature::with_config(LightClustersConfig {
        tile_size: 16,
        cluster_count_z: 8,
        max_lights_per_cluster: 32,
    });
    let mut graph = RhiRenderGraph::new(64, 64);
    let world = World::new();
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &world);

    assert!(graph.try_set_output("light_cluster_params").is_ok());
    assert!(graph.try_set_output("light_clusters").is_ok());
}

#[test]
fn opaque_pass_keeps_the_light_clusters_pass_live() {
    let feature = AcaciaLightClustersFeature::new();
    let mut graph = RhiRenderGraph::new(64, 64);
    let world = World::new();
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&crate::features::AcaciaOpaqueFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&acacia_post::AcaciaTonemapFeature::new(), &mut graph, &world);
    graph.import_texture("swapchain", acacia_gpu::GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&acacia_post::AcaciaCompositeFeature, &mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("the clustered graph compiles");
    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
    assert_eq!(names, vec!["light_clusters", "unlit_forward", "tonemap", "composite"]);
}

#[test]
#[cfg(feature = "shader-authoring")]
fn cluster_shader_preprocesses() {
    let source = crate::shader_registry::compose(
        &crate::shader_registry::LIGHT_CLUSTERS,
        &std::collections::BTreeSet::new(),
    );
    assert!(source.contains("fn cs_main"));
    assert!(source.contains("LightCluster"));
    assert!(source.contains("fn light_attenuation"));
    assert!(source.contains("fn light_range_window"));
    assert!(source.contains("fn spot_cone_overlaps_cluster"));
    assert!(source.contains("fn light_cluster_score"));
}
