use super::*;
use acacia_ecs::GlobalTransform3D;
use acacia_render::CurrentRenderCamera;
use acacia_render3d::{Camera3D, Projection};

#[test]
fn config_is_sanitized() {
    let feature = ForwardPlusLightingFeature::with_config(ForwardPlusConfig {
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
    let feature = ForwardPlusLightingFeature::new();
    assert_eq!(feature.id(), "acacia::forward_plus_lighting");
    assert_eq!(
        feature.requires(),
        vec![PipelineSlot::Buffer("light_buffer".into())]
    );
    assert!(feature
        .produces()
        .contains(&PipelineSlot::Buffer("forward_plus_clusters".into())));
}

#[test]
fn clusters_span_the_render_cameras_clip_planes() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let spawn_camera = |world: &mut World, priority: i32, near: f32, far: f32| {
        let entity = world.spawn();
        world.add_component(
            entity,
            Camera3D {
                projection: Projection::Perspective {
                    fov_y: 1.0,
                    aspect: 1.0,
                    near,
                    far,
                },
                priority,
                ..Camera3D::default()
            },
        );
        world.add_component(entity, GlobalTransform3D::identity());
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

    let params = ForwardPlusLightingFeature::new().cluster_params(64, 32, &world);

    assert_eq!((params.near_plane, params.far_plane), (0.5, 5000.0));
    assert_eq!((params.tile_count_x, params.tile_count_y), (4, 2));
}

#[test]
fn build_creates_cluster_buffers() {
    let feature = ForwardPlusLightingFeature::with_config(ForwardPlusConfig {
        tile_size: 16,
        cluster_count_z: 8,
        max_lights_per_cluster: 32,
    });
    let mut graph = RenderGraph::new(64, 64);
    let world = World::new();
    feature.build(&mut graph, &world);

    assert!(graph.try_set_output("forward_plus_params").is_ok());
    assert!(graph.try_set_output("forward_plus_clusters").is_ok());
    assert!(graph.try_set_output("forward_plus_light_indices").is_ok());
}

#[test]
fn opaque_pass_keeps_forward_plus_pass_live_when_available() {
    let feature = ForwardPlusLightingFeature::new();
    let mut graph = RenderGraph::new(64, 64);
    let world = World::new();
    feature.build(&mut graph, &world);
    crate::features::OpaqueUnlitFeature.build(&mut graph, &world);
    acacia_post::TonemapFeature::new().build(&mut graph, &world);
    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    acacia_post::CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("forward plus graph should compile");
    let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec![
            "forward_plus_lighting",
            "unlit_forward",
            "tonemap",
            "composite"
        ]
    );
}

#[test]
#[cfg(feature = "shader-authoring")]
fn cluster_shader_preprocesses() {
    let source = crate::shader_registry::compose(
        &crate::shader_registry::FORWARD_PLUS_CLUSTER,
        &std::collections::BTreeSet::new(),
    );
    assert!(source.contains("fn cs_main"));
    assert!(source.contains("ForwardPlusCluster"));
}
