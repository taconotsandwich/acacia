use acacia_app::App;

#[cfg(not(target_arch = "wasm32"))]
use crate::RuntimeConfig;
use crate::RuntimeError;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_startup_node(
    app: &mut App,
    data_dir: &std::path::Path,
    config: &RuntimeConfig,
) -> Result<(), RuntimeError> {
    let Some(node_path) = config
        .startup_node_bin
        .as_deref()
        .map(|path| data_dir.join(path))
    else {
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

pub(crate) fn load_startup_node_bytes(
    app: &mut App,
    path_display: &str,
    bytes: &[u8],
) -> Result<(), RuntimeError> {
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
        return Err(RuntimeError::Node(acacia_node::NodeError::DuplicateNodeId(
            node_id,
        )));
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
        name: "SpriteRenderer2D",
        descriptor_key: "acacia.render2d.SpriteRenderer2D",
    },
    PresentationComponent {
        name: "Animator2D",
        descriptor_key: "acacia.render2d.Animator2D",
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
        name: "BillboardRenderer3D",
        descriptor_key: "acacia.render3d.BillboardRenderer3D",
    },
    PresentationComponent {
        name: "SkinnedMeshRenderer3D",
        descriptor_key: "acacia.render3d.SkinnedMeshRenderer3D",
    },
    PresentationComponent {
        name: "Decal3D",
        descriptor_key: "acacia.render3d.Decal3D",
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
        name: "VideoPlayer",
        descriptor_key: "acacia.video.VideoPlayer",
    },
    PresentationComponent {
        name: "ParticleEmitter",
        descriptor_key: "acacia.particles3d.ParticleSystem3D",
    },
    PresentationComponent {
        name: "ParticleSystem3D",
        descriptor_key: "acacia.particles3d.ParticleSystem3D",
    },
    PresentationComponent {
        name: "ParticleEmitter2D",
        descriptor_key: "acacia.particles2d.ParticleSystem2D",
    },
    PresentationComponent {
        name: "ParticleSystem2D",
        descriptor_key: "acacia.particles2d.ParticleSystem2D",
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
/// pipeline. The producer (`acacia-build`) resolves the project's selected
/// camera renderer asset (2D or 3D) plus its feature assets and bakes the
/// compiled `PipelineConfig` into the runtime manifest; this decodes that
/// payload and layers its features onto the live `RenderPipeline` through the
/// render crate's composition authority. There is no C#-at-boot renderer
/// resolution -- the managed roundtrip this replaced is gone.
///
/// Called once during boot (see `boot_project`), before the startup node and
/// first frame, and only when the `acacia-render` feature is compiled in: a
/// renderer-less binary has no pipeline to merge onto. A clean no-op when the
/// project baked no renderer payload (the plugin default stands). A malformed
/// payload, an unknown feature id, or a renderer/dimension mismatch is a hard
/// startup failure.
#[cfg(all(not(target_arch = "wasm32"), feature = "acacia-render"))]
pub(crate) fn apply_project_renderer_merge(
    world: &mut acacia_ecs::World,
    config: &RuntimeConfig,
) -> Result<(), RuntimeError> {
    let Some(payload) = config.renderer_pipeline.as_deref() else {
        return Ok(());
    };
    let pipeline = acacia_render::PipelineConfig::from_binary(payload).map_err(|error| {
        RuntimeError::Startup(format!(
            "baked renderer pipeline payload is malformed: {error}"
        ))
    })?;
    apply_compiled_renderer(world, &pipeline)
}

/// Merge a decoded renderer pipeline onto the live pipeline through the render
/// crate's composition authority (reached via the scripting-FFI feature
/// builder, the single crate that constructs the concrete downstream features).
///
/// Available whenever the build carries scripting plus at least one renderer
/// package: the feature builder constructs 2D features (render2d, ui overlays)
/// under `acacia-render2d` and the full 3D stack under `acacia-render3d`, so a
/// 2D-only player can honor an authored 2D camera renderer.
#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-render",
    feature = "scripting",
    any(feature = "acacia-render2d", feature = "acacia-render3d")
))]
fn apply_compiled_renderer(
    world: &mut acacia_ecs::World,
    pipeline: &acacia_render::PipelineConfig,
) -> Result<(), RuntimeError> {
    acacia_script_cs::ffi::render_pipeline::apply_project_pipeline(world, pipeline)
        .map_err(RuntimeError::Startup)?;
    tracing::info!("applied build-compiled project renderer (additive startup merge)");
    Ok(())
}

/// Fallback for render-capable builds without the concrete feature builder. The
/// builder lives in the scripting-FFI crate and needs both `scripting` and a
/// renderer package (`acacia-render2d` or `acacia-render3d`) to construct any
/// authored feature; a render-core-only or scripting-less build has neither. A
/// baked payload cannot be honored here, so surface it as a hard failure rather
/// than silently dropping the authored renderer.
#[cfg(all(
    not(target_arch = "wasm32"),
    feature = "acacia-render",
    not(all(
        feature = "scripting",
        any(feature = "acacia-render2d", feature = "acacia-render3d")
    ))
))]
fn apply_compiled_renderer(
    _world: &mut acacia_ecs::World,
    _pipeline: &acacia_render::PipelineConfig,
) -> Result<(), RuntimeError> {
    Err(RuntimeError::Startup(
        "project baked a renderer pipeline, but this build lacks the render feature builder \
         (requires scripting plus a renderer package: acacia-render2d or acacia-render3d)"
            .to_string(),
    ))
}

#[cfg(all(test, feature = "server"))]
mod server_world_tests {
    use acacia_ecs::disable::Disabled;
    use uuid::Uuid;

    use super::*;

    fn node_binary(component_tables: &str) -> (Uuid, Vec<u8>) {
        let node_id = Uuid::from_u128(0x20);
        let source = format!(
            r#"
[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "mixed-server-world"
format_version = 1

[[node]]
id = "{node_id}"
name = "Root"
dimension = "2d"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]

{component_tables}
"#
        );
        let node_file = acacia_node::parse_node_file(&source).unwrap();
        (
            node_id,
            acacia_node::binary::write_binary(&node_file).unwrap(),
        )
    }

    #[test]
    fn mixed_world_keeps_simulation_components_and_strips_presentation() {
        let (node_id, bytes) = node_binary(
            r#"
[node.components."acacia.core.Disabled"]

[node.components.Camera2D]
Zoom = 1.0
"#,
        );
        let mut app = App::new();
        app.add_plugin(acacia_node::NodePlugin);

        load_startup_node_bytes(&mut app, "mixed.bin", &bytes).unwrap();

        let entity = app.world.lookup_by_id(node_id).unwrap();
        assert!(app.world.get_component::<Disabled>(entity).is_some());
    }

    #[test]
    fn stable_presentation_descriptor_ids_are_stripped() {
        let key = acacia_api_desc::DescriptorKey::new("acacia.render2d.Camera2D").unwrap();
        let stable_id = key.descriptor_id().to_string();
        let (_, bytes) = node_binary(&format!(
            "[node.components.\"{stable_id}\"]\nfields = {{}}\n"
        ));
        let mut node_file = acacia_node::binary::read_binary(&bytes).unwrap();

        let stripped = strip_server_presentation_components(&mut node_file);

        assert_eq!(stripped, vec![stable_id]);
        assert!(node_file.nodes[0].components.is_empty());
    }

    #[test]
    fn additive_node_loads_use_the_server_presentation_policy() {
        let (node_id, bytes) = node_binary(
            r#"
[node.components."acacia.core.Disabled"]

[node.components.Camera2D]
Zoom = 1.0
"#,
        );
        let mut app = App::new();
        app.add_plugin(acacia_node::NodePlugin);
        install_server_node_load_policy(&mut app);
        let node_file = acacia_node::binary::read_binary(&bytes).unwrap();

        acacia_node::load_node_file_into_world(&mut app.world, &node_file).unwrap();

        let entity = app.world.lookup_by_id(node_id).unwrap();
        assert!(app.world.get_component::<Disabled>(entity).is_some());
    }

    #[test]
    fn presentation_filter_matches_canonical_descriptor_keys() {
        for component in PRESENTATION_COMPONENTS {
            assert_eq!(
                acacia_node::default_descriptor_key_for_component(component.name).as_str(),
                component.descriptor_key,
                "presentation component {} drifted from the canonical descriptor registry",
                component.name
            );
        }
    }

    #[test]
    fn unknown_authoritative_components_remain_fatal() {
        let (_, bytes) = node_binary(
            r#"
[node.components.ServerSimulationState]
value = 1
"#,
        );
        let mut app = App::new();
        app.add_plugin(acacia_node::NodePlugin);

        let error = load_startup_node_bytes(&mut app, "unknown.bin", &bytes).unwrap_err();

        assert!(matches!(
            error,
            RuntimeError::Node(acacia_node::NodeError::UnknownComponent(component))
                if component == "ServerSimulationState"
        ));
    }
}
