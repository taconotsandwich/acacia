use acacia_app::App;

#[cfg(any(not(target_arch = "wasm32"), feature = "acacia-rendering"))]
use crate::RuntimeConfig;
use crate::RuntimeError;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_startup_node(
    app: &mut App,
    data_dir: &std::path::Path,
    config: &RuntimeConfig,
) -> Result<(), RuntimeError> {
    let Some(node_path) = config.startup_node_bin.as_deref().map(|path| data_dir.join(path)) else {
        tracing::info!("no startup node configured; starting with an empty world");
        return Ok(());
    };

    if !node_path.exists() {
        return Err(RuntimeError::Startup(format!(
            "startup node {} does not exist",
            node_path.display()
        )));
    }

    let display_path = node_path.display().to_string();
    let bytes = std::fs::read(&node_path)?;
    load_startup_node_bytes(app, &display_path, &bytes)?;
    tracing::info!(
        "loaded startup node {}{}",
        display_path,
        config
            .startup_world
            .as_deref()
            .map(|world| format!(" from {world}"))
            .unwrap_or_default()
    );
    Ok(())
}

pub(crate) fn load_startup_node_bytes(app: &mut App, path_display: &str, bytes: &[u8]) -> Result<(), RuntimeError> {
    let node_file = acacia_node::binary::read_binary(bytes)?;
    #[cfg(feature = "server")]
    let mut node_file = node_file;
    #[cfg(feature = "server")]
    {
        let stripped = strip_server_presentation_components(&mut node_file);
        if !stripped.is_empty() {
            tracing::info!(
                count = stripped.len(),
                components = ?stripped,
                "stripped presentation components from the dedicated-server world"
            );
        }
    }
    let node_id = node_file.header.id;
    if app
        .world
        .resource::<acacia_node::LoadedNodeRegistry>()
        .is_loaded(node_id)
    {
        return Err(RuntimeError::Node(acacia_node::NodeError::DuplicateNodeId(node_id)));
    }

    let load = acacia_node::load_node_file_into_world(&mut app.world, &node_file)?;
    app.world
        .register_component::<acacia_node::LoadedNodeOwner>("LoadedNodeOwner");
    for &entity in &load.all_entities {
        app.world
            .add_component(entity, acacia_node::LoadedNodeOwner(load.node_id));
    }
    app.world
        .resource_mut::<acacia_node::LoadedNodeRegistry>()
        .register_node(acacia_node::LoadedNode {
            node_id: load.node_id,
            name: load.node_name,
            path: path_display.to_string(),
            root_entities: load.root_entities,
        });
    Ok(())
}

#[cfg(feature = "server")]
pub(crate) fn install_server_node_load_policy(app: &mut App) {
    app.world.insert_resource(server_node_load_policy());
}

#[cfg(feature = "server")]
#[derive(Clone, Copy)]
struct PresentationComponent {
    name: &'static str,
    descriptor_key: &'static str,
}

#[cfg(feature = "server")]
const PRESENTATION_COMPONENTS: &[PresentationComponent] = &[
    PresentationComponent {
        name: "Camera2D",
        descriptor_key: "acacia.render2d.Camera2D",
    },
    PresentationComponent {
        name: "SpriteRenderer",
        descriptor_key: "acacia.render2d.SpriteRenderer",
    },
    PresentationComponent {
        name: "Animator2D",
        descriptor_key: "acacia.animation.Animator2D",
    },
    PresentationComponent {
        name: "YSort",
        descriptor_key: "acacia.render2d.YSort",
    },
    PresentationComponent {
        name: "IsometricSort",
        descriptor_key: "acacia.render2d.IsometricSort",
    },
    PresentationComponent {
        name: "ParallaxLayer",
        descriptor_key: "acacia.render2d.ParallaxLayer",
    },
    PresentationComponent {
        name: "PointLight2D",
        descriptor_key: "acacia.render2d.PointLight2D",
    },
    PresentationComponent {
        name: "DirectionalLight2D",
        descriptor_key: "acacia.render2d.DirectionalLight2D",
    },
    PresentationComponent {
        name: "AmbientLight2D",
        descriptor_key: "acacia.render2d.AmbientLight2D",
    },
    PresentationComponent {
        name: "ShadowCaster2D",
        descriptor_key: "acacia.render2d.ShadowCaster2D",
    },
    PresentationComponent {
        name: "Camera3D",
        descriptor_key: "acacia.render3d.Camera3D",
    },
    PresentationComponent {
        name: "MeshFilter3D",
        descriptor_key: "acacia.render3d.MeshFilter3D",
    },
    PresentationComponent {
        name: "MeshRenderer3D",
        descriptor_key: "acacia.render3d.MeshRenderer3D",
    },
    PresentationComponent {
        name: "BillboardRenderer",
        descriptor_key: "acacia.render3d.BillboardRenderer",
    },
    PresentationComponent {
        name: "SkinnedMeshRenderer3D",
        descriptor_key: "acacia.render3d.SkinnedMeshRenderer3D",
    },
    PresentationComponent {
        name: "Decal",
        descriptor_key: "acacia.render3d.Decal",
    },
    PresentationComponent {
        name: "DirectionalLight3D",
        descriptor_key: "acacia.render3d.DirectionalLight3D",
    },
    PresentationComponent {
        name: "PointLight3D",
        descriptor_key: "acacia.render3d.PointLight3D",
    },
    PresentationComponent {
        name: "SpotLight3D",
        descriptor_key: "acacia.render3d.SpotLight3D",
    },
    PresentationComponent {
        name: "LineRenderer3D",
        descriptor_key: "acacia.render3d.LineRenderer3D",
    },
    PresentationComponent {
        name: "TrailRenderer3D",
        descriptor_key: "acacia.render3d.TrailRenderer3D",
    },
    PresentationComponent {
        name: "UICanvas",
        descriptor_key: "acacia.ui.Canvas",
    },
    PresentationComponent {
        name: "AudioSource2D",
        descriptor_key: "acacia.audio.AudioSource2D",
    },
    PresentationComponent {
        name: "AudioListener2D",
        descriptor_key: "acacia.audio.AudioListener2D",
    },
    PresentationComponent {
        name: "AudioSource3D",
        descriptor_key: "acacia.audio.AudioSource3D",
    },
    PresentationComponent {
        name: "AudioListener3D",
        descriptor_key: "acacia.audio.AudioListener3D",
    },
    PresentationComponent {
        name: "WaterSurface",
        descriptor_key: "acacia.water.WaterSurface",
    },
    PresentationComponent {
        name: "Buoyancy",
        descriptor_key: "acacia.water.Buoyancy",
    },
    PresentationComponent {
        name: "CpuParticleSystem3D",
        descriptor_key: "acacia.particles3d.CpuParticleSystem3D",
    },
    PresentationComponent {
        name: "GpuParticleSystem3D",
        descriptor_key: "acacia.particles3d.GpuParticleSystem3D",
    },
    PresentationComponent {
        name: "CpuParticleSystem2D",
        descriptor_key: "acacia.particles2d.CpuParticleSystem2D",
    },
    PresentationComponent {
        name: "GpuParticleSystem2D",
        descriptor_key: "acacia.particles2d.GpuParticleSystem2D",
    },
    PresentationComponent {
        name: "Atmosphere",
        descriptor_key: "acacia.environment.Atmosphere",
    },
    PresentationComponent {
        name: "SkyCubemap",
        descriptor_key: "acacia.environment.SkyCubemap",
    },
    PresentationComponent {
        name: "VolumetricFog",
        descriptor_key: "acacia.environment.VolumetricFog",
    },
    PresentationComponent {
        name: "VolumetricClouds",
        descriptor_key: "acacia.environment.VolumetricClouds",
    },
];

#[cfg(feature = "server")]
fn strip_server_presentation_components(node_file: &mut acacia_node::NodeFile) -> Vec<String> {
    server_node_load_policy().filter_node_file(node_file)
}

#[cfg(feature = "server")]
fn server_node_load_policy() -> acacia_node::NodeLoadPolicy {
    let mut policy = acacia_node::NodeLoadPolicy::default();
    for component in PRESENTATION_COMPONENTS {
        policy.ignore_component_identity(component.name);
        policy.ignore_component_identity(component.descriptor_key);
        let key = acacia_api_desc::DescriptorKey::new(component.descriptor_key)
            .expect("built-in presentation descriptor keys are valid");
        policy.ignore_component_identity(key.descriptor_id().to_string());
    }
    policy
}

/// Apply the project's build-time-compiled renderer onto the plugin-assembled
/// pipeline. The producer (`acacia-build`) compiles the project's camera
/// renderer assets plus their feature assets and bakes each `PipelineConfig`
/// into the runtime manifest; this decodes the default renderer of the camera
/// kind the build draws through (Camera2D in a 2D-only build, Camera3D
/// otherwise) and merges its features onto the live `RenderPipeline` through the
/// render crate's constructor registry, which each render package populated
/// during its plugin build. Every other baked renderer of that camera kind is
/// first composed onto the plugin baseline into `CameraRenderers`, for the
/// cameras that name it. There is no C#-at-boot renderer resolution -- the
/// managed roundtrip this replaced is gone.
///
/// Called once during boot on every player -- native C#-script, native
/// Rust-script, and wasm -- before the startup node and first frame, and only
/// when the `acacia-rendering` feature is compiled in: a renderer-less binary has
/// no pipeline to merge onto. A clean no-op when the project baked no renderer
/// payload (the plugin default stands). A malformed payload, an unknown feature
/// id, or a missing registry/pipeline is a hard failure. A feature a renderer
/// turns on that its rendering path draws without is logged once here, and the
/// renderer draws without it. The error type is the portable `String` because
/// `RuntimeError::Startup` is absent on wasm.
#[cfg(feature = "acacia-rendering")]
pub(crate) fn apply_project_renderer_merge(
    world: &mut acacia_ecs::World,
    config: &RuntimeConfig,
) -> Result<(), String> {
    let draws_2d = config.is_2d_only();
    let default = if draws_2d {
        config.renderers.default_camera2d
    } else {
        config.renderers.default_camera3d
    };
    for renderer in &config.renderers.renderers {
        if Some(renderer.id) == default {
            continue;
        }
        let pipeline = decode_baked_renderer(&renderer.pipeline)?;
        let kind = if acacia_render::config::is_2d_renderer_config(&pipeline) {
            acacia_render::CameraSourceKind::Camera2D
        } else {
            acacia_render::CameraSourceKind::Camera3D
        };
        if acacia_render::config::is_2d_renderer_config(&pipeline) != draws_2d
            && !world
                .get_resource::<acacia_render::CameraRenderers>()
                .is_some_and(|renderers| renderers.kind_pipeline(kind).is_some())
        {
            continue;
        }
        let dropped = acacia_render::config::compose_camera_renderer(world, renderer.id, kind, &pipeline)?;
        log_dropped_features(&dropped);
    }
    for (kind, renderer) in [
        (
            acacia_render::CameraSourceKind::Camera2D,
            config.renderers.default_camera2d,
        ),
        (
            acacia_render::CameraSourceKind::Camera3D,
            config.renderers.default_camera3d,
        ),
    ] {
        let Some(renderer) = renderer else {
            continue;
        };
        if config.renderers.pipeline(renderer).is_none() {
            continue;
        }
        if Some(renderer) != default
            && !world
                .get_resource::<acacia_render::CameraRenderers>()
                .is_some_and(|renderers| renderers.pipeline(renderer).is_some())
        {
            continue;
        }
        if world.get_resource::<acacia_render::CameraRenderers>().is_none() {
            world.insert_resource(acacia_render::CameraRenderers::default());
        }
        world
            .resource_mut::<acacia_render::CameraRenderers>()
            .set_default(kind, renderer);
    }
    let Some(payload) = default.and_then(|id| config.renderers.pipeline(id)) else {
        return Ok(());
    };
    let pipeline = decode_baked_renderer(payload)?;
    log_dropped_features(&acacia_render::config::apply_authored_pipeline(world, &pipeline)?);
    #[cfg(feature = "acacia-rendering2d")]
    acacia_render2d::apply_sort_settings(world, &pipeline);
    tracing::info!("applied build-compiled project renderer (additive startup merge)");
    Ok(())
}

#[cfg(feature = "acacia-rendering")]
fn log_dropped_features(dropped: &[String]) {
    for message in dropped {
        tracing::error!("project renderer: {message}");
    }
}

#[cfg(feature = "acacia-rendering")]
fn decode_baked_renderer(payload: &[u8]) -> Result<acacia_render::PipelineConfig, String> {
    acacia_render::PipelineConfig::from_binary(payload)
        .map_err(|error| format!("baked renderer pipeline payload is malformed: {error}"))
}

#[cfg(all(test, feature = "server"))]
#[path = "tests/world_boot/server_world_tests/mod.rs"]
mod server_world_tests;

#[cfg(test)]
mod startup_bytes_tests {
    use uuid::Uuid;

    use super::*;

    #[test]
    fn load_startup_node_bytes_registers_valid_node_and_rejects_corrupt_bytes() {
        let mut app = App::new();
        app.add_plugin(acacia_node::NodePlugin);

        assert!(load_startup_node_bytes(&mut app, "corrupt.bin", b"not-a-node-binary").is_err());

        let node_id = Uuid::from_u128(0x21);
        let source = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-000000000021"
name = "startup-world"
format_version = 1

[[node]]
id = "{node_id}"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#
        );
        let node_file = acacia_node::parse_node_file(&source).unwrap();
        let bytes = acacia_node::binary::write_binary(&node_file).unwrap();

        load_startup_node_bytes(&mut app, "startup.bin", &bytes).unwrap();
        assert!(
            app.world
                .resource::<acacia_node::LoadedNodeRegistry>()
                .is_loaded(node_file.header.id)
        );
        assert!(app.world.lookup_by_id(node_id).is_some());
    }
}
