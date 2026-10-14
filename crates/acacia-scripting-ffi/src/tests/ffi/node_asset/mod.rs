use super::{
    acacia_node_asset_instantiate, acacia_node_asset_load_ref, acacia_node_asset_root_dimension,
    acacia_node_asset_unload,
};
use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::{AssetServer, HandleState};
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiTransform3D, FfiVec3, StatusCode};

mod pending_root;

fn one_node_toml(asset_id: uuid::Uuid, node_id: uuid::Uuid) -> String {
    format!(
        r#"[node_file]
id = "{asset_id}"
name = "Test Node"
format_version = 1

[[node]]
id = "{node_id}"
name = "Root"
dimension = "3d"

[node.transform_3d]
position = [0.0, 0.0, 0.0]
rotation = [0.0, 0.0, 0.0, 1.0]
scale = [1.0, 1.0, 1.0]
"#
    )
}

fn general_root_toml(asset_id: uuid::Uuid, node_id: uuid::Uuid) -> String {
    format!(
        r#"[node_file]
id = "{asset_id}"
name = "General Node"
format_version = 1

[[node]]
id = "{node_id}"
name = "Root"
dimension = "general"
"#
    )
}

fn identity_transform() -> FfiTransform3D {
    FfiTransform3D {
        position: FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        rotation: FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    }
}

/// Insert a loaded node asset into `world`, set the world pointer, and return a
/// live node asset handle. The world pointer remains set on return so the caller
/// can drive `acacia_node_asset_instantiate`.
fn load_handle(world: &mut World, toml: &str) -> u64 {
    let mut server = AssetServer::new();
    server.register_loader(acacia_node::NodeAssetLoader);
    let id = AssetId::new();
    let payload =
        acacia_node::binary::write_binary(&acacia_node::parse_node_file(toml).unwrap()).unwrap();
    let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, &payload);
    assert_eq!(loaded.state(), HandleState::Loaded);
    world.insert_resource(server);
    assert!(set_world_ptr(world as *mut World));
    let handle = unsafe { acacia_node_asset_load_ref(id.uuid().as_bytes().as_ptr()) };
    assert_ne!(handle, 0);
    handle
}

#[test]
fn node_asset_load_ref_null_returns_zero() {
    let handle = unsafe { acacia_node_asset_load_ref(std::ptr::null()) };
    assert_eq!(handle, 0);
}

#[test]
fn node_asset_load_ref_no_world_returns_zero() {
    let bytes = [0u8; 16];
    let handle = unsafe { acacia_node_asset_load_ref(bytes.as_ptr()) };
    assert_eq!(handle, 0);
}

#[test]
fn node_asset_root_dimension_rejects_null_output() {
    let status = unsafe { acacia_node_asset_root_dimension(1, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_asset_root_dimension_reads_loaded_asset_root_kind() {
    clear_world_ptr();
    let mut world = World::new();
    acacia_node::register_node_runtime_components(&mut world);
    world.insert_resource(acacia_node::NodeComponentRegistry::default());

    let handle = load_handle(
        &mut world,
        &general_root_toml(uuid::Uuid::new_v4(), uuid::Uuid::new_v4()),
    );

    let mut dimension = 255u8;
    let status = unsafe { acacia_node_asset_root_dimension(handle, &mut dimension as *mut u8) };
    clear_world_ptr();

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(dimension, acacia_node::NodeDimension::General.as_u8());
}

#[test]
fn node_asset_load_ref_uses_asset_server_handle() {
    clear_world_ptr();
    let mut world = World::new();
    let mut server = AssetServer::new();
    server.register_loader(acacia_node::NodeAssetLoader);

    let id = AssetId::new();
    let asset_id = uuid::Uuid::new_v4();
    let node_id = uuid::Uuid::new_v4();
    let toml = one_node_toml(asset_id, node_id);
    let payload =
        acacia_node::binary::write_binary(&acacia_node::parse_node_file(&toml).unwrap()).unwrap();
    let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, &payload);
    assert_eq!(loaded.state(), HandleState::Loaded);

    world.insert_resource(server);
    assert!(set_world_ptr(&mut world as *mut World));

    let handle = unsafe { acacia_node_asset_load_ref(id.uuid().as_bytes().as_ptr()) };
    assert_ne!(handle, 0);
    assert_eq!(
        crate::ffi::asset::acacia_handle_state(handle),
        HandleState::Loaded as u8
    );
    assert_eq!(acacia_node_asset_unload(handle), StatusCode::Ok);
    assert!(clear_world_ptr());
}

#[cfg(feature = "dimension-3d")]
#[test]
fn node_asset_instantiate_uses_loaded_node_asset() {
    clear_world_ptr();
    let mut world = World::new();
    acacia_node::register_node_runtime_components(&mut world);
    world.insert_resource(acacia_node::NodeComponentRegistry::default());

    let mut server = AssetServer::new();
    server.register_loader(acacia_node::NodeAssetLoader);

    let id = AssetId::new();
    let asset_id = uuid::Uuid::new_v4();
    let node_id = uuid::Uuid::new_v4();
    let toml = one_node_toml(asset_id, node_id);
    let payload =
        acacia_node::binary::write_binary(&acacia_node::parse_node_file(&toml).unwrap()).unwrap();
    let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, &payload);
    assert_eq!(loaded.state(), HandleState::Loaded);

    world.insert_resource(server);
    assert!(set_world_ptr(&mut world as *mut World));

    let handle = unsafe { acacia_node_asset_load_ref(id.uuid().as_bytes().as_ptr()) };
    assert_ne!(handle, 0);

    let transform = FfiTransform3D {
        position: FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        rotation: FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    };
    let entity = acacia_node_asset_instantiate(handle, spawn_options(transform, 2));
    assert_ne!(entity, FfiEntity(0));
    assert_eq!(acacia_node_asset_unload(handle), StatusCode::Ok);
    assert!(clear_world_ptr());
    let entity = acacia_core::Entity::from(entity);
    let source = world
        .get_component::<acacia_node::NodeInstanceSource>(entity)
        .unwrap();
    assert_eq!(source.asset_id, Some(id));
    assert_ne!(id.uuid(), asset_id);
    assert_eq!(source.source_node, node_id);
    assert_eq!(source.instance_root, entity);
}

/// A general-rooted asset instantiates when no world pose is requested.
#[test]
fn node_asset_instantiate_general_root_without_transform_succeeds() {
    clear_world_ptr();
    let mut world = World::new();
    acacia_node::register_node_runtime_components(&mut world);
    world.insert_resource(acacia_node::NodeComponentRegistry::default());

    let handle = load_handle(
        &mut world,
        &general_root_toml(uuid::Uuid::new_v4(), uuid::Uuid::new_v4()),
    );

    let entity = acacia_node_asset_instantiate(handle, spawn_options(identity_transform(), 0));
    clear_world_ptr();

    assert_ne!(
        entity,
        FfiEntity(0),
        "general root spawns without placement"
    );
    let root = acacia_core::Entity::from(entity);
    assert_eq!(
        acacia_node::node_dimension(&world, root),
        Some(acacia_node::NodeDimension::General)
    );
}

/// Requesting 3D placement on a general-rooted asset is
/// rejected: a general node has no transform to place. The failure surfaces as a
/// null entity plus a descriptive last-error, never a silent identity placement.
#[cfg(feature = "dimension-3d")]
#[test]
fn node_asset_instantiate_general_root_with_transform_rejected() {
    clear_world_ptr();
    let mut world = World::new();
    acacia_node::register_node_runtime_components(&mut world);
    world.insert_resource(acacia_node::NodeComponentRegistry::default());

    let handle = load_handle(
        &mut world,
        &general_root_toml(uuid::Uuid::new_v4(), uuid::Uuid::new_v4()),
    );

    let entity = acacia_node_asset_instantiate(handle, spawn_options(identity_transform(), 2));
    clear_world_ptr();

    assert_eq!(
        entity,
        FfiEntity(0),
        "root placement on a general root is rejected"
    );
    let mut buf = [0u8; 256];
    let len = unsafe {
        acacia_scripting_core::error_buffer::acacia_get_last_error(
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    assert!(len > 0, "a descriptive error is set on rejection");
    let detail = std::str::from_utf8(&buf[..len as usize]).expect("error is valid utf8");
    assert!(
        detail.contains("3D placement requires a 3D root"),
        "error must name the placement violation, got: {detail}"
    );
}

/// Without the 3D engine package, a 3D world pose is rejected before allocation.
#[cfg(not(feature = "dimension-3d"))]
#[test]
fn node_asset_instantiate_with_transform_requires_core3d() {
    clear_world_ptr();
    let mut world = World::new();
    acacia_node::register_node_runtime_components(&mut world);
    world.insert_resource(acacia_node::NodeComponentRegistry::default());

    let handle = load_handle(
        &mut world,
        &general_root_toml(uuid::Uuid::new_v4(), uuid::Uuid::new_v4()),
    );

    let entity = acacia_node_asset_instantiate(handle, spawn_options(identity_transform(), 2));
    clear_world_ptr();

    assert_eq!(
        entity,
        FfiEntity(0),
        "root placement without the 3D package is rejected"
    );
    let mut buf = [0u8; 256];
    let len = unsafe {
        acacia_scripting_core::error_buffer::acacia_get_last_error(
            buf.as_mut_ptr(),
            buf.len() as i32,
        )
    };
    assert!(len > 0, "a descriptive error is set on rejection");
    let detail = std::str::from_utf8(&buf[..len as usize]).expect("error is valid utf8");
    assert!(
        detail.contains("requires the 3D engine package"),
        "error must name the missing 3D package, got: {detail}"
    );
}

#[test]
fn node_asset_instantiate_no_world_returns_null_entity() {
    let transform = FfiTransform3D {
        position: FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        rotation: FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        },
    };
    let entity = acacia_node_asset_instantiate(0, spawn_options(transform, 2));
    assert_eq!(entity, FfiEntity(0), "returns null entity without world");
}

fn spawn_options(
    pose_3d: FfiTransform3D,
    placement: u8,
) -> acacia_scripting_core::FfiNodeSpawnOptions {
    acacia_scripting_core::FfiNodeSpawnOptions {
        parent: FfiEntity(0),
        placement,
        keep_world_pose: 0,
        pose_3d,
        pose_2d: acacia_scripting_core::FfiTransform2D {
            position: acacia_scripting_core::FfiVec2 { x: 0.0, y: 0.0 },
            rotation: 0.0,
            scale: acacia_scripting_core::FfiVec2 { x: 1.0, y: 1.0 },
        },
    }
}

#[test]
fn node_asset_ffi_reserves_until_flush_and_keeps_data_after_unload() {
    use acacia_scripting_core::script_commands::{flush_core_commands, DeferredWorldScope};
    clear_world_ptr();
    let mut world = World::new();
    acacia_node::ensure_node_runtime(&mut world);
    let handle = load_handle(
        &mut world,
        &general_root_toml(uuid::Uuid::new_v4(), uuid::Uuid::new_v4()),
    );
    let scope = DeferredWorldScope::enter(&mut world);
    let root = acacia_node_asset_instantiate(handle, spawn_options(identity_transform(), 0));
    assert_ne!(root.0, 0);
    let mut dimension = 255;
    assert_eq!(
        unsafe { crate::ffi::node::acacia_node_get_dimension(root, &mut dimension) },
        StatusCode::Ok
    );
    assert_eq!(dimension, acacia_node::NodeDimension::General.as_u8());
    assert_eq!(acacia_node_asset_unload(handle), StatusCode::Ok);
    scope.commit();
    assert!(world.is_reserved_entity(root.into()));
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    assert!(acacia_node::is_node_entity(&world, root.into()));
    assert_eq!(world.alive_count(), 1);
    clear_world_ptr();
}

#[test]
fn node_asset_ffi_rollback_leaves_no_spawned_nodes() {
    use acacia_scripting_core::script_commands::DeferredWorldScope;
    clear_world_ptr();
    let mut world = World::new();
    acacia_node::ensure_node_runtime(&mut world);
    let handle = load_handle(
        &mut world,
        &general_root_toml(uuid::Uuid::new_v4(), uuid::Uuid::new_v4()),
    );
    let root;
    {
        let _scope = DeferredWorldScope::enter(&mut world);
        root = acacia_node_asset_instantiate(handle, spawn_options(identity_transform(), 0));
        assert_ne!(root.0, 0);
    }
    assert!(!world.is_alive(root.into()));
    assert_eq!(world.alive_count(), 0);
    assert_eq!(acacia_node_asset_unload(handle), StatusCode::Ok);
    clear_world_ptr();
}
