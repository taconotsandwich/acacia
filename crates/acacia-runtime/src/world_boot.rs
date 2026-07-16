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
        tracing::info!("no startup node configured; starting default world");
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

/// Scripting-stripped runtimes have no managed dispatcher to resolve the
/// project's renderer asset through, so the additive merge is a clean no-op --
/// exactly the behavior the merge already promises when no renderer resolves.
#[cfg(all(not(target_arch = "wasm32"), not(feature = "scripting")))]
#[cfg_attr(not(feature = "acacia-render"), allow(dead_code))]
pub(crate) fn apply_project_renderer_merge(
    _world: &mut acacia_ecs::World,
    _config: &RuntimeConfig,
) {
}

/// Run the additive startup merge once: invoke the managed
/// `ApplyProjectRenderer` entry, which loads the project's authored camera renderer
/// asset and merges its features onto the plugin-assembled `RenderPipeline`.
///
/// Called once during boot, after `pre_cache_acaciadata` (so the renderer and
/// its feature assets resolve from the managed `DataBridge` cache without
/// re-entering FFI) and before the first frame. A clean no-op when the project
/// has no managed runtime (e.g. headless tests) or no callback resolved. On a
/// non-zero return the merge failed (unloadable renderer, unknown feature id,
/// rendering-path mismatch, ...); the managed side already wrote the detail to
/// stderr, and this surfaces it loudly at `error` level.
///
/// Boot only calls this when the `acacia-render` feature is compiled in
/// (see `boot_project`): a renderer-less binary (headless/server) has no
/// pipeline to merge onto, and the managed apply entry would call
/// `acacia_render_pipeline_*` natives that were compiled out. The `dead_code`
/// allowance covers those builds, where only the tests still exercise this.
#[cfg(all(not(target_arch = "wasm32"), feature = "scripting"))]
#[cfg_attr(not(feature = "acacia-render"), allow(dead_code))]
pub(crate) fn apply_project_renderer_merge(world: &mut acacia_ecs::World, config: &RuntimeConfig) {
    let Some(apply) = world
        .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
        .and_then(|play| play.apply_project_renderer)
    else {
        return;
    };

    let Some(_world_guard) =
        acacia_script_cs::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
    else {
        tracing::error!("failed to enter world pointer while applying the project renderer");
        return;
    };

    let source_kind = if config.is_2d_only() { 1 } else { 0 };

    // Safety: `apply` was resolved from an `[UnmanagedCallersOnly]` method with
    // the `(i32) -> i32` signature.
    let rc = unsafe { apply(source_kind) };
    if rc == 0 {
        let source_label = if source_kind == 1 {
            "Camera2D"
        } else {
            "Camera3D"
        };
        tracing::info!("applied project {source_label} renderer asset (additive startup merge)");
    } else {
        tracing::error!(
            "project renderer additive merge failed (code {rc}); the authored renderer asset \
             was not applied -- see the managed error above"
        );
    }
}

pub(crate) fn ensure_visible_world(app: &mut App) {
    #[cfg(not(feature = "acacia-render3d"))]
    let _ = app;

    #[cfg(feature = "acacia-render3d")]
    {
        let has_camera = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render::Camera3D>(entity)
                .is_some()
        });
        let has_mesh = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render::MeshRenderer>(entity)
                .is_some()
        });
        #[cfg(feature = "acacia-ui")]
        let has_ui = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_ui::UICanvas>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-ui"))]
        let has_ui = false;
        #[cfg(feature = "acacia-render2d")]
        let has_camera_2d = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render2d::Camera2D>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-render2d"))]
        let has_camera_2d = false;
        #[cfg(feature = "acacia-render2d")]
        let has_sprite = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_render2d::SpriteRenderer2D>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-render2d"))]
        let has_sprite = false;
        #[cfg(feature = "acacia-render2d")]
        let has_tilemap = app.world.all_entities().any(|entity| {
            app.world
                .get_component::<acacia_tilemap::Tilemap>(entity)
                .is_some()
        });
        #[cfg(not(feature = "acacia-render2d"))]
        let has_tilemap = false;

        // 2D worlds own their own camera + renderer set (`Camera2D` +
        // `SpriteRenderer2D`/`Tilemap`). Don't spawn the 3D default camera or
        // cube over them; that would composite a placeholder over 2D output.
        let world_has_2d = has_camera_2d || has_sprite || has_tilemap;

        if !has_camera && !world_has_2d {
            spawn_default_camera(app);
        }
        if !has_mesh && !has_ui && !world_has_2d {
            spawn_default_cube(app);
        }
    }
}

#[cfg(feature = "acacia-render3d")]
fn spawn_default_camera(app: &mut App) {
    let entity = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    let transform = acacia_ecs::GlobalTransform3D {
        position: glam::Vec3::new(0.0, 0.0, 4.0),
        rotation: glam::Quat::IDENTITY,
        scale: glam::Vec3::ONE,
    };
    app.world.add_component(
        entity,
        acacia_ecs::LocalTransform3D {
            position: transform.position,
            rotation: transform.rotation,
            scale: transform.scale,
        },
    );
    app.world.add_component(entity, transform);
    let camera = acacia_render::Camera3D {
        clear_mode: acacia_render::CameraClearMode::SolidColor,
        clear_color: [0.035, 0.04, 0.055, 1.0],
        ..Default::default()
    };
    app.world.add_component(entity, camera);
}

#[cfg(feature = "acacia-render3d")]
fn spawn_default_cube(app: &mut App) {
    let mesh_id = acacia_core::AssetId::from_uuid(uuid::Uuid::from_u128(
        0xacac_1a00_0000_0000_0000_0000_0000_0001,
    ));
    let material_id = acacia_render::MaterialId(acacia_core::AssetId::from_uuid(
        uuid::Uuid::from_u128(0xacac_1a00_0000_0000_0000_0000_0000_0002),
    ));

    let mesh = acacia_loader::Handle::<acacia_mesh::Mesh>::new(mesh_id);
    mesh.set_loading();
    mesh.set_loaded(acacia_mesh::cube_mesh());

    if let Some(materials) = app
        .world
        .get_resource_mut::<acacia_material::MaterialStore>()
    {
        if !materials.contains(material_id) {
            materials.insert(
                material_id,
                acacia_material::UnlitMaterial {
                    base_color: [0.2, 0.65, 1.0, 1.0],
                    ..Default::default()
                },
            );
        }
    }

    let entity = acacia_node::create_node(&mut app.world, acacia_node::NodeDimension::D3);
    app.world.add_component(
        entity,
        acacia_render::MeshFilter {
            mesh,
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        entity,
        acacia_render::MeshRenderer {
            material: material_id,
            enabled: true,
            sort_layer: 0,
            sort_order: 0,
            casts_shadows: false,
        },
    );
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
