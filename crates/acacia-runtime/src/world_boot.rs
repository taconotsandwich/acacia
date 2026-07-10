use acacia_app::App;

#[cfg(not(target_arch = "wasm32"))]
use crate::RuntimeConfig;
use crate::RuntimeError;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_startup_node(app: &mut App, data_dir: &std::path::Path, config: &RuntimeConfig) {
    let Some(node_path) = config
        .startup_node_bin
        .as_deref()
        .map(|path| data_dir.join(path))
    else {
        tracing::info!("no startup node configured; starting default world");
        return;
    };

    if !node_path.exists() {
        tracing::warn!("startup node {} does not exist", node_path.display());
        return;
    }

    let display_path = node_path.display().to_string();
    let result = (|| -> Result<(), RuntimeError> {
        let bytes = std::fs::read(&node_path)?;
        load_startup_node_bytes(app, &display_path, &bytes)
    })();

    match result {
        Ok(()) => tracing::info!(
            "loaded startup node {}{}",
            display_path,
            config
                .startup_world
                .as_deref()
                .map(|world| format!(" from {world}"))
                .unwrap_or_default()
        ),
        Err(err) => tracing::error!("failed to load startup node {display_path}: {err}"),
    }
}

pub(crate) fn load_startup_node_bytes(
    app: &mut App,
    path_display: &str,
    bytes: &[u8],
) -> Result<(), RuntimeError> {
    let node_file = acacia_node::binary::read_binary(bytes)?;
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
#[cfg(not(target_arch = "wasm32"))]
#[cfg_attr(not(feature = "acacia-render"), allow(dead_code))]
pub(crate) fn apply_project_renderer_merge(world: &mut acacia_ecs::World, config: &RuntimeConfig) {
    let Some(apply) = world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .and_then(|play| play.apply_project_renderer)
    else {
        return;
    };

    let Some(_world_guard) =
        acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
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
    let mut camera = acacia_render::Camera3D::default();
    camera.clear_mode = acacia_render::CameraClearMode::SolidColor;
    camera.clear_color = [0.035, 0.04, 0.055, 1.0];
    app.world.add_component(entity, camera);
}

#[cfg(feature = "acacia-render3d")]
fn spawn_default_cube(app: &mut App) {
    let mesh_id = acacia_core::AssetId::from_uuid(uuid::Uuid::from_u128(
        0xacac_1a00_0000_0000_0000_000000000001,
    ));
    let material_id = acacia_render::MaterialId(acacia_core::AssetId::from_uuid(
        uuid::Uuid::from_u128(0xacac_1a00_0000_0000_0000_000000000002),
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
