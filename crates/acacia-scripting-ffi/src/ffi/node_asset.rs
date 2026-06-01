use acacia_core::AssetId;
use acacia_ecs::transform3d::LocalTransform3D;
use acacia_loader::handle::UntypedHandle;
use acacia_loader::{AssetServer, HandleState};

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiTransform3D, StatusCode};

fn loaded_node_asset(handle: u64) -> Result<acacia_node::NodeFile, String> {
    let Some(asset) = crate::ffi::asset::asset_handles().get(&handle) else {
        return Err("invalid node asset handle".to_string());
    };
    let Some(typed) = asset.handle().typed::<acacia_node::NodeAsset>() else {
        return Err("handle is not a NodeAsset".to_string());
    };
    match typed.state() {
        HandleState::Loaded => {}
        HandleState::Failed => {
            return Err(typed
                .error()
                .map(|error| error.to_string())
                .unwrap_or_else(|| "node asset load failed".to_string()));
        }
        state => {
            return Err(format!("node asset is not loaded: {state:?}"));
        }
    }
    typed
        .get()
        .map(|tree_asset| tree_asset.0.clone())
        .ok_or_else(|| "node asset data is missing".to_string())
}

unsafe fn override_set_from_raw(
    overrides_ptr: *const u8,
    overrides_len: i32,
) -> Result<acacia_node::NodeOverrideSet, String> {
    if overrides_len < 0 {
        return Err("node override byte length cannot be negative".to_string());
    }
    if overrides_len == 0 {
        return Ok(acacia_node::NodeOverrideSet::new());
    }
    if overrides_ptr.is_null() {
        return Err("null node override pointer".to_string());
    }
    let bytes = std::slice::from_raw_parts(overrides_ptr, overrides_len as usize);
    acacia_node::node_override_set_from_binary(bytes)
        .map_err(|err| format!("node overrides are not valid binary: {err}"))
}

unsafe fn copy_utf8(text: &str, out_ptr: *mut u8, out_len: i32) -> i32 {
    let bytes = text.as_bytes();
    if out_ptr.is_null() || out_len <= 0 {
        return bytes.len() as i32;
    }
    let copy_len = bytes.len().min(out_len as usize);
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, copy_len);
    bytes.len() as i32
}

/// Load a node asset by stable asset id. Returns a non-zero node asset handle
/// on success, or 0 on error.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_asset_load_ref(asset_id_ptr: *const u8) -> u64 {
    if asset_id_ptr.is_null() {
        set_last_error("null node asset id pointer");
        return 0;
    }

    let bytes = std::slice::from_raw_parts(asset_id_ptr, 16);
    let id = AssetId::from_uuid(uuid::Uuid::from_bytes(bytes.try_into().unwrap()));

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(server) => server,
            None => {
                set_last_error("AssetServer not found");
                return 0;
            }
        };

        let handle = server.load::<acacia_node::NodeAsset>(id);
        let untyped = UntypedHandle::from_typed(&handle);
        crate::ffi::asset::alloc_asset_handle(untyped)
    }) {
        Some(handle) => handle,
        None => {
            set_last_error("no world pointer set");
            0
        }
    }
}

/// Unload a node asset handle previously returned by `acacia_node_asset_load_ref`.
#[no_mangle]
pub extern "C" fn acacia_node_asset_unload(handle: u64) -> StatusCode {
    if handle == 0 {
        set_last_error("invalid node asset handle");
        return StatusCode::InvalidArgument;
    }

    crate::ffi::asset::release_asset_handle(handle)
}

/// Instantiate a loaded node asset at the given transform.
///
/// Returns the root entity of the instantiated node asset, or a null entity
/// (bits == 0) on failure.
#[no_mangle]
pub extern "C" fn acacia_node_asset_instantiate(
    handle: u64,
    transform: FfiTransform3D,
) -> FfiEntity {
    let tree_file = match loaded_node_asset(handle) {
        Ok(tree_file) => tree_file,
        Err(err) => {
            set_last_error(&err);
            return FfiEntity(0);
        }
    };

    let local_transform: LocalTransform3D = transform.into();

    match with_world_mut(|world| {
        let registry = match world.remove_resource::<acacia_node::NodeComponentRegistry>() {
            Some(r) => r,
            None => {
                set_last_error("NodeComponentRegistry not found");
                return FfiEntity(0);
            }
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            acacia_node::instantiate_node_file(world, &registry, &tree_file, Some(local_transform))
        }));
        world.insert_resource(registry);
        let result = match result {
            Ok(result) => result,
            Err(_) => {
                set_last_error("node asset instantiation panicked");
                return FfiEntity(0);
            }
        };
        match result {
            Ok(load_result) => {
                if let Some(&root) = load_result.root_entities.first() {
                    acacia_node::mark_node_entities(world, &load_result.all_entities);
                    root.into()
                } else {
                    set_last_error("node asset has no root entities");
                    FfiEntity(0)
                }
            }
            Err(e) => {
                set_last_error(&format!("node asset instantiation failed: {e}"));
                FfiEntity(0)
            }
        }
    }) {
        Some(entity) => entity,
        None => {
            set_last_error("no world pointer set");
            FfiEntity(0)
        }
    }
}

/// Instantiate a loaded node asset with a binary node override stream.
///
/// Returns the root entity of the instantiated node asset, or a null entity
/// (bits == 0) on failure.
///
/// # Safety
///
/// `overrides_ptr` must point to `overrides_len` valid binary override bytes when
/// `overrides_len` is non-zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_asset_instantiate_with_overrides(
    handle: u64,
    transform: FfiTransform3D,
    overrides_ptr: *const u8,
    overrides_len: i32,
) -> FfiEntity {
    let override_set = match override_set_from_raw(overrides_ptr, overrides_len) {
        Ok(overrides) => overrides,
        Err(err) => {
            set_last_error(&err);
            return FfiEntity(0);
        }
    };

    let tree_file = match loaded_node_asset(handle) {
        Ok(tree_file) => tree_file,
        Err(err) => {
            set_last_error(&err);
            return FfiEntity(0);
        }
    };

    let local_transform: LocalTransform3D = transform.into();
    let source_path = format!("asset://{}", tree_file.header.id);

    match with_world_mut(|world| {
        let registry = match world.remove_resource::<acacia_node::NodeComponentRegistry>() {
            Some(r) => r,
            None => {
                set_last_error("NodeComponentRegistry not found");
                return FfiEntity(0);
            }
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            acacia_node::instantiate_node_asset_with_override_set(
                world,
                &registry,
                &tree_file,
                &source_path,
                Some(local_transform),
                &override_set,
            )
        }));
        world.insert_resource(registry);
        let result = match result {
            Ok(result) => result,
            Err(_) => {
                set_last_error("node asset instantiation with overrides panicked");
                return FfiEntity(0);
            }
        };
        match result {
            Ok(load_result) => {
                if let Some(&root) = load_result.root_entities.first() {
                    acacia_node::mark_node_entities(world, &load_result.all_entities);
                    root.into()
                } else {
                    set_last_error("node asset has no root entities");
                    FfiEntity(0)
                }
            }
            Err(e) => {
                set_last_error(&format!(
                    "node asset instantiation with overrides failed: {e}"
                ));
                FfiEntity(0)
            }
        }
    }) {
        Some(entity) => entity,
        None => {
            set_last_error("no world pointer set");
            FfiEntity(0)
        }
    }
}

/// Validate a binary node override stream against a loaded node asset.
///
/// Returns the required UTF-8 JSON byte length. If `out_ptr` is non-null and
/// `out_len` is positive, copies as many bytes as fit. Returns -1 on fatal FFI
/// errors; schema problems are returned as diagnostics JSON.
///
/// # Safety
///
/// `overrides_ptr` must point to `overrides_len` valid binary override bytes when
/// `overrides_len` is non-zero. `out_ptr` must point to `out_len` writable
/// bytes when non-null.
#[no_mangle]
pub unsafe extern "C" fn acacia_node_asset_validate_overrides(
    handle: u64,
    overrides_ptr: *const u8,
    overrides_len: i32,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    if out_len < 0 {
        set_last_error("node override validation output length cannot be negative");
        return -1;
    }

    let override_set = match override_set_from_raw(overrides_ptr, overrides_len) {
        Ok(overrides) => overrides,
        Err(err) => {
            set_last_error(&err);
            return -1;
        }
    };

    let tree_file = match loaded_node_asset(handle) {
        Ok(tree_file) => tree_file,
        Err(err) => {
            set_last_error(&err);
            return -1;
        }
    };

    let json = match with_world(|world| {
        let Some(registry) = world.get_resource::<acacia_node::NodeComponentRegistry>() else {
            return Err("NodeComponentRegistry not found".to_string());
        };

        let diagnostics =
            acacia_node::validate_node_override_set(&tree_file, registry, &override_set);
        serde_json::to_string(&diagnostics)
            .map_err(|err| format!("failed to serialize node override diagnostics: {err}"))
    }) {
        Some(Ok(json)) => json,
        Some(Err(err)) => {
            set_last_error(&err);
            return -1;
        }
        None => {
            set_last_error("no world pointer set");
            return -1;
        }
    };

    copy_utf8(&json, out_ptr, out_len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_api_desc::FieldId;
    use acacia_ecs::World;
    use acacia_loader::AssetServer;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::{FfiQuat, FfiVec3};

    fn one_node_toml(asset_id: uuid::Uuid, node_id: uuid::Uuid) -> String {
        format!(
            r#"[node_file]
id = "{asset_id}"
name = "Test Node"
format_version = 1

[[node]]
id = "{node_id}"
name = "Root"
"#
        )
    }

    fn render_node_toml(
        asset_id: uuid::Uuid,
        node_id: uuid::Uuid,
        mesh_id: AssetId,
        material_id: AssetId,
    ) -> String {
        let mut components = toml::Table::new();
        let (camera_key, camera_payload) = stable_component_payload(
            "Camera3D",
            vec![
                ("ProjectionType", toml::Value::String("Perspective".into())),
                ("Fov", toml::Value::Float(60.0)),
                ("Near", toml::Value::Float(0.1)),
                ("Far", toml::Value::Float(1000.0)),
                ("Priority", toml::Value::Integer(0)),
                ("Enabled", toml::Value::Boolean(true)),
                ("ClearMode", toml::Value::String("Skybox".into())),
                ("RenderType", toml::Value::String("Base".into())),
                ("ClearColorR", toml::Value::Float(0.0)),
                ("ClearColorG", toml::Value::Float(0.0)),
                ("ClearColorB", toml::Value::Float(0.0)),
                ("ClearColorA", toml::Value::Float(1.0)),
                ("ViewportX", toml::Value::Float(0.0)),
                ("ViewportY", toml::Value::Float(0.0)),
                ("ViewportWidth", toml::Value::Float(1.0)),
                ("ViewportHeight", toml::Value::Float(1.0)),
                ("CullingMask", toml::Value::Integer(u32::MAX as i64)),
                ("TargetTexture", toml::Value::Integer(0)),
            ],
        );
        let (mesh_filter_key, mesh_filter_payload) = stable_component_payload(
            "MeshFilter3D",
            vec![("Mesh", toml::Value::String(mesh_id.to_string()))],
        );
        let (mesh_renderer_key, mesh_renderer_payload) = stable_component_payload(
            "MeshRenderer3D",
            vec![
                ("Material", toml::Value::String(material_id.to_string())),
                ("Enabled", toml::Value::Boolean(true)),
                ("SortLayer", toml::Value::Integer(0)),
                ("SortOrder", toml::Value::Integer(0)),
                ("CastsShadows", toml::Value::Boolean(true)),
            ],
        );
        components.insert(camera_key, camera_payload);
        components.insert(mesh_filter_key, mesh_filter_payload);
        components.insert(mesh_renderer_key, mesh_renderer_payload);

        let tree = acacia_node::NodeFile {
            header: acacia_node::NodeHeader {
                id: asset_id,
                name: "Render Node".to_string(),
                format_version: 1,
                settings: Default::default(),
            },
            nodes: vec![acacia_node::NodeData {
                id: node_id,
                name: "Root".to_string(),
                order: 0,
                parent: None,
                transform_3d: Default::default(),
                transform_2d: None,
                components,
                scripts: toml::Table::new(),
                instance: None,
                overrides: None,
            }],
        };

        acacia_node::to_toml_string(&tree).unwrap()
    }

    fn stable_component_payload(
        component: &str,
        fields: Vec<(&str, toml::Value)>,
    ) -> (String, toml::Value) {
        let component_key = acacia_node::default_descriptor_key_for_component(component);
        let mut stable_fields = toml::Table::new();
        for (field, value) in fields {
            let field_id = FieldId::from_component_field(&component_key, field);
            stable_fields.insert(field_id.to_string(), value);
        }

        let mut payload = toml::Table::new();
        payload.insert(
            acacia_node::file::COMPONENT_FIELDS_FIELD.to_string(),
            toml::Value::Table(stable_fields),
        );
        (
            component_key.descriptor_id().to_string(),
            toml::Value::Table(payload),
        )
    }

    fn binary_overrides(operations: Vec<Vec<u8>>) -> Vec<u8> {
        let mut bytes = Vec::new();
        write_u32(&mut bytes, 0x564F_4E41);
        write_u16(&mut bytes, 2);
        write_u16(&mut bytes, 0);
        write_u32(&mut bytes, operations.len() as u32);
        for operation in operations {
            bytes.extend(operation);
        }
        bytes
    }

    fn binary_set_property(
        source_node: uuid::Uuid,
        component: &str,
        property: &str,
        value: Vec<u8>,
    ) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.push(4);
        bytes.push(1);
        bytes.extend_from_slice(source_node.as_bytes());
        let component_key = acacia_node::default_descriptor_key_for_component(component);
        let component_id = component_key.descriptor_id();
        let field_id = FieldId::from_component_field(&component_key, property);
        bytes.extend_from_slice(component_id.uuid().as_bytes());
        bytes.extend_from_slice(field_id.uuid().as_bytes());
        bytes.extend(value);
        bytes
    }

    fn value_bool(value: bool) -> Vec<u8> {
        vec![1, if value { 1 } else { 0 }]
    }

    fn value_i64(value: i64) -> Vec<u8> {
        let mut bytes = vec![2];
        bytes.extend_from_slice(&value.to_le_bytes());
        bytes
    }

    fn value_f64(value: f64) -> Vec<u8> {
        let mut bytes = vec![3];
        bytes.extend_from_slice(&value.to_le_bytes());
        bytes
    }

    fn value_string(value: &str) -> Vec<u8> {
        let mut bytes = vec![4];
        write_string(&mut bytes, value);
        bytes
    }

    fn value_f64_array(values: &[f64]) -> Vec<u8> {
        let mut bytes = vec![5];
        write_u32(&mut bytes, values.len() as u32);
        for value in values {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    fn write_string(bytes: &mut Vec<u8>, value: &str) {
        write_u32(bytes, value.len() as u32);
        bytes.extend_from_slice(value.as_bytes());
    }

    fn write_u16(bytes: &mut Vec<u8>, value: u16) {
        bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn write_u32(bytes: &mut Vec<u8>, value: u32) {
        bytes.extend_from_slice(&value.to_le_bytes());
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
    fn node_asset_load_ref_uses_asset_server_handle() {
        clear_world_ptr();
        let mut world = World::new();
        let mut server = AssetServer::new();
        server.register_loader(acacia_node::NodeAssetLoader);

        let id = AssetId::new();
        let asset_id = uuid::Uuid::new_v4();
        let node_id = uuid::Uuid::new_v4();
        let toml = one_node_toml(asset_id, node_id);
        let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, toml.as_bytes());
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
        let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, toml.as_bytes());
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
        let entity = acacia_node_asset_instantiate(handle, transform);
        assert_ne!(entity, FfiEntity(0));
        assert_eq!(acacia_node_asset_unload(handle), StatusCode::Ok);
        assert!(clear_world_ptr());
    }

    #[test]
    fn node_asset_instantiate_with_overrides_applies_binary_overrides() {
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
        let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, toml.as_bytes());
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
        let overrides = binary_overrides(vec![binary_set_property(
            node_id,
            "Transform3D",
            "position",
            value_f64_array(&[2.0, 3.0, 4.0]),
        )]);
        let entity = unsafe {
            acacia_node_asset_instantiate_with_overrides(
                handle,
                transform,
                overrides.as_ptr(),
                overrides.len() as i32,
            )
        };

        assert_ne!(entity, FfiEntity(0));
        let entity: acacia_core::Entity = entity.into();
        let local = world
            .get_component::<LocalTransform3D>(entity)
            .expect("spawned entity should have a transform");
        assert_eq!(local.position, glam::Vec3::new(2.0, 3.0, 4.0));
        assert_eq!(acacia_node_asset_unload(handle), StatusCode::Ok);
        assert!(clear_world_ptr());
    }

    #[test]
    fn node_asset_validate_overrides_returns_diagnostics_json() {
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
        let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, toml.as_bytes());
        assert_eq!(loaded.state(), HandleState::Loaded);

        world.insert_resource(server);
        assert!(set_world_ptr(&mut world as *mut World));

        let handle = unsafe { acacia_node_asset_load_ref(id.uuid().as_bytes().as_ptr()) };
        assert_ne!(handle, 0);

        let overrides = binary_overrides(vec![binary_set_property(
            node_id,
            "Transform3D",
            "position",
            value_i64(1),
        )]);
        let required = unsafe {
            acacia_node_asset_validate_overrides(
                handle,
                overrides.as_ptr(),
                overrides.len() as i32,
                std::ptr::null_mut(),
                0,
            )
        };
        assert!(required > 0);

        let mut bytes = vec![0u8; required as usize];
        let written = unsafe {
            acacia_node_asset_validate_overrides(
                handle,
                overrides.as_ptr(),
                overrides.len() as i32,
                bytes.as_mut_ptr(),
                bytes.len() as i32,
            )
        };
        assert_eq!(written, required);
        let json = std::str::from_utf8(&bytes).unwrap();
        assert!(json.contains("\"InvalidSchema\""));
        assert!(json.contains("Transform3D/position"));

        assert_eq!(acacia_node_asset_unload(handle), StatusCode::Ok);
        assert!(clear_world_ptr());
    }

    #[test]
    fn node_asset_binary_render_overrides_spawn_runtime_components() {
        clear_world_ptr();
        let mut world = World::new();
        acacia_node::register_node_runtime_components(&mut world);
        world.register_component::<acacia_render::Camera3D>("Camera3D");
        world.register_component::<acacia_render::MeshFilter>("MeshFilter3D");
        world.register_component::<acacia_render::MeshRenderer>("MeshRenderer3D");
        let mut registry = acacia_node::NodeComponentRegistry::new();
        acacia_render::register_camera_descriptor(&mut registry);
        acacia_render::register_mesh_filter_descriptor(&mut registry);
        acacia_render::register_mesh_renderer_descriptor(&mut registry);
        world.insert_resource(registry);

        let mut server = AssetServer::new();
        server.register_loader(acacia_node::NodeAssetLoader);

        let id = AssetId::new();
        let asset_id = uuid::Uuid::new_v4();
        let node_id = uuid::Uuid::new_v4();
        let mesh_id = AssetId::new();
        let material_id = AssetId::new();
        let toml = render_node_toml(asset_id, node_id, mesh_id, material_id);
        let loaded = server.load_from_bytes::<acacia_node::NodeAsset>(id, toml.as_bytes());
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
        let overrides = binary_overrides(vec![
            binary_set_property(
                node_id,
                "Camera3D",
                "ProjectionType",
                value_string("Perspective"),
            ),
            binary_set_property(node_id, "Camera3D", "Fov", value_f64(75.0)),
            binary_set_property(node_id, "Camera3D", "Near", value_f64(0.2)),
            binary_set_property(node_id, "Camera3D", "Far", value_f64(500.0)),
            binary_set_property(node_id, "Camera3D", "Enabled", value_bool(true)),
            binary_set_property(node_id, "Camera3D", "Priority", value_i64(3)),
            binary_set_property(node_id, "Camera3D", "ClearMode", value_string("SolidColor")),
            binary_set_property(node_id, "Camera3D", "RenderType", value_string("Base")),
            binary_set_property(node_id, "Camera3D", "ClearColorR", value_f64(0.25)),
            binary_set_property(node_id, "Camera3D", "ClearColorG", value_f64(0.5)),
            binary_set_property(node_id, "Camera3D", "ClearColorB", value_f64(0.75)),
            binary_set_property(node_id, "Camera3D", "ClearColorA", value_f64(1.0)),
            binary_set_property(node_id, "Camera3D", "ViewportX", value_f64(0.0)),
            binary_set_property(node_id, "Camera3D", "ViewportY", value_f64(0.0)),
            binary_set_property(node_id, "Camera3D", "ViewportWidth", value_f64(1.0)),
            binary_set_property(node_id, "Camera3D", "ViewportHeight", value_f64(1.0)),
            binary_set_property(node_id, "Camera3D", "CullingMask", value_i64(7)),
            binary_set_property(node_id, "Camera3D", "TargetTexture", value_i64(0)),
            binary_set_property(
                node_id,
                "MeshFilter3D",
                "Mesh",
                value_string(&mesh_id.to_string()),
            ),
            binary_set_property(
                node_id,
                "MeshRenderer3D",
                "Material",
                value_string(&material_id.to_string()),
            ),
            binary_set_property(node_id, "MeshRenderer3D", "Enabled", value_bool(true)),
            binary_set_property(node_id, "MeshRenderer3D", "SortLayer", value_i64(2)),
            binary_set_property(node_id, "MeshRenderer3D", "SortOrder", value_i64(11)),
            binary_set_property(node_id, "MeshRenderer3D", "CastsShadows", value_bool(false)),
        ]);

        let entity = unsafe {
            acacia_node_asset_instantiate_with_overrides(
                handle,
                transform,
                overrides.as_ptr(),
                overrides.len() as i32,
            )
        };

        assert_ne!(entity, FfiEntity(0));
        let entity: acacia_core::Entity = entity.into();
        let camera = world
            .get_component::<acacia_render::Camera3D>(entity)
            .expect("spawned entity should have a camera");
        assert_eq!(camera.priority, 3);
        assert_eq!(
            camera.clear_mode,
            acacia_render::CameraClearMode::SolidColor
        );
        assert_eq!(camera.clear_color, [0.25, 0.5, 0.75, 1.0]);
        assert_eq!(camera.culling_mask, 7);
        match camera.projection {
            acacia_render::Projection::Perspective {
                fov_y, near, far, ..
            } => {
                assert!((fov_y.to_degrees() - 75.0).abs() < 0.001);
                assert_eq!(near, 0.2);
                assert_eq!(far, 500.0);
            }
            acacia_render::Projection::Orthographic { .. } => {
                panic!("expected perspective camera");
            }
        }

        let filter = world
            .get_component::<acacia_render::MeshFilter>(entity)
            .expect("spawned entity should have a mesh filter");
        assert_eq!(filter.mesh.id(), mesh_id);

        let renderer = world
            .get_component::<acacia_render::MeshRenderer>(entity)
            .expect("spawned entity should have a mesh renderer");
        assert_eq!(renderer.material.0, material_id);
        assert!(renderer.enabled);
        assert_eq!(renderer.sort_layer, 2);
        assert_eq!(renderer.sort_order, 11);
        assert!(!renderer.casts_shadows);

        assert_eq!(acacia_node_asset_unload(handle), StatusCode::Ok);
        assert!(clear_world_ptr());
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
        let entity = acacia_node_asset_instantiate(0, transform);
        assert_eq!(entity, FfiEntity(0), "returns null entity without world");
    }
}
