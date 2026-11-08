use super::*;
use acacia_input::InputResource;

unsafe extern "C" fn test_reload_input(
    asset_id_ptr: *const u8,
    asset_id_len: i32,
    payload_ptr: *const u8,
    payload_len: i32,
) -> i32 {
    // SAFETY: the reload bridge passes the same readable id and payload
    // buffers that `test_load_fn` reads.
    unsafe { test_load_fn(asset_id_ptr, asset_id_len, 0, payload_ptr, payload_len) }
}

fn input_asset_payload(map: &str, map_key: &str, action_key: &str) -> Vec<u8> {
    bake(&format!(
        r#"
type = "InputActionMapAsset"
[maps.{map}]
id = "{map_key}"
[maps.{map}.actions.Use]
type = "Button"
id = "{action_key}"
[[maps.{map}.actions.Use.bindings]]
path = "Keyboard/Space"
"#
    ))
}

fn dispatch_input_asset(
    world: &mut acacia_ecs::World,
    id: &str,
    payload: &[u8],
    reload: bool,
) -> StatusCode {
    // SAFETY: `id` and `payload` are live for their whole lengths.
    acacia_scripting_core::ffi::world_ptr::enter_world(world, |_| unsafe {
        if reload {
            acacia_data_reload(
                id.as_ptr(),
                id.len() as i32,
                payload.as_ptr(),
                payload.len() as i32,
            )
        } else {
            acacia_data_load(
                id.as_ptr(),
                id.len() as i32,
                payload.as_ptr(),
                payload.len() as i32,
            )
        }
    })
    .expect("no world is bound")
}

#[test]
fn duplicate_action_key_across_assets_is_a_config_error_before_managed_load() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();
    let mut world = acacia_ecs::World::new();
    install_test_data_bridge(&mut world, &["InputActionMapAsset"]);
    let first = input_asset_payload("Gameplay", "gameplay", "shared-action");
    let duplicate = input_asset_payload("Menu", "menu", "shared-action");
    assert_eq!(
        dispatch_input_asset(&mut world, "first", &first, false),
        StatusCode::Ok
    );
    let status = dispatch_input_asset(&mut world, "second", &duplicate, false);
    assert_eq!(status, StatusCode::InternalError);
    assert_eq!(LOAD_CALLS.lock().unwrap().len(), 1);
    assert!(world.resource::<DataAssetStore>().get("second").is_none());
    assert_eq!(
        world
            .resource::<DataAssetStore>()
            .get("first")
            .unwrap()
            .payload,
        first
    );
    assert_eq!(world.resource::<InputResource>().action_maps.maps.len(), 1);
}

#[test]
fn duplicate_map_key_across_assets_is_a_config_error_before_managed_reload() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();
    let mut world = acacia_ecs::World::new();
    install_test_data_bridge(&mut world, &["InputActionMapAsset"]);
    world.resource_mut::<DataDispatcher>().reload = Some(test_reload_input);
    let first = input_asset_payload("Gameplay", "shared-map", "first-action");
    let second = input_asset_payload("Menu", "menu", "second-action");
    let duplicate = input_asset_payload("RenamedMenu", "shared-map", "second-action");
    assert_eq!(
        dispatch_input_asset(&mut world, "first", &first, false),
        StatusCode::Ok
    );
    assert_eq!(
        dispatch_input_asset(&mut world, "second", &second, false),
        StatusCode::Ok
    );
    assert_eq!(
        dispatch_input_asset(&mut world, "second", &duplicate, true),
        StatusCode::InternalError
    );
    assert_eq!(LOAD_CALLS.lock().unwrap().len(), 2);
    assert_eq!(
        world
            .resource::<DataAssetStore>()
            .get("second")
            .unwrap()
            .payload,
        second
    );
    let input = world.resource::<InputResource>();
    assert!(input.action_maps.maps.contains_key("Gameplay"));
    assert!(input.action_maps.maps.contains_key("Menu"));
    assert!(!input.action_maps.maps.contains_key("RenamedMenu"));
}

#[test]
fn replacing_one_asset_removes_only_its_old_maps() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for reload in [false, true] {
        reset_for_test();
        let mut world = acacia_ecs::World::new();
        install_test_data_bridge(&mut world, &["InputActionMapAsset"]);
        world.resource_mut::<DataDispatcher>().reload = Some(test_reload_input);
        let first = input_asset_payload("Gameplay", "gameplay", "first-action");
        let second = input_asset_payload("Menu", "menu", "second-action");
        let replacement = input_asset_payload("Movement", "gameplay", "first-action");
        assert_eq!(
            dispatch_input_asset(&mut world, "first", &first, false),
            StatusCode::Ok
        );
        assert_eq!(
            dispatch_input_asset(&mut world, "second", &second, false),
            StatusCode::Ok
        );
        assert_eq!(
            dispatch_input_asset(&mut world, "first", &replacement, reload),
            StatusCode::Ok
        );
        let input = world.resource::<InputResource>();
        assert_eq!(input.action_maps.maps.len(), 2);
        assert!(!input.action_maps.maps.contains_key("Gameplay"));
        assert!(input.action_maps.maps.contains_key("Movement"));
        assert!(input.action_maps.maps.contains_key("Menu"));
        drop(input);
        assert_eq!(
            world
                .resource::<DataAssetStore>()
                .get("first")
                .unwrap()
                .payload,
            replacement
        );
        assert_eq!(
            world
                .resource::<DataAssetStore>()
                .get("second")
                .unwrap()
                .payload,
            second
        );
    }
}

#[test]
fn failed_managed_load_keeps_native_maps_and_cached_payload_unchanged() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();
    let mut world = acacia_ecs::World::new();
    install_test_data_bridge(&mut world, &["InputActionMapAsset"]);
    let first = input_asset_payload("Gameplay", "gameplay", "first-action");
    let replacement = input_asset_payload("Movement", "gameplay", "first-action");
    assert_eq!(
        dispatch_input_asset(&mut world, "first", &first, false),
        StatusCode::Ok
    );
    world.resource_mut::<DataDispatcher>().load = Some(failing_load_fn);
    assert_eq!(
        dispatch_input_asset(&mut world, "first", &replacement, false),
        StatusCode::InternalError
    );
    let input = world.resource::<InputResource>();
    assert_eq!(input.action_maps.maps.len(), 1);
    assert!(input.action_maps.maps.contains_key("Gameplay"));
    drop(input);
    assert_eq!(
        world
            .resource::<DataAssetStore>()
            .get("first")
            .unwrap()
            .payload,
        first
    );
}

#[test]
fn evicting_an_asset_frees_only_its_owned_map_identities() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();
    let mut world = acacia_ecs::World::new();
    install_test_data_bridge(&mut world, &["InputActionMapAsset"]);
    let first = input_asset_payload("Gameplay", "gameplay", "first-action");
    let second = input_asset_payload("Menu", "menu", "second-action");
    assert_eq!(
        dispatch_input_asset(&mut world, "first", &first, false),
        StatusCode::Ok
    );
    assert_eq!(
        dispatch_input_asset(&mut world, "second", &second, false),
        StatusCode::Ok
    );
    // SAFETY: `b"first"` is 5 readable UTF-8 bytes.
    let status = acacia_scripting_core::ffi::world_ptr::enter_world(&mut world, |_| unsafe {
        acacia_data_evict(b"first".as_ptr(), 5)
    })
    .expect("no world is bound");
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(world.resource::<InputResource>().action_maps.maps.len(), 1);
    assert!(
        world
            .resource::<InputResource>()
            .action_maps
            .maps
            .contains_key("Menu")
    );
    assert!(world.resource::<DataAssetStore>().get("first").is_none());
    assert_eq!(
        dispatch_input_asset(&mut world, "new-owner", &first, false),
        StatusCode::Ok
    );
}

unsafe extern "C" fn failing_evict_input(_id: *const u8, _len: i32) -> i32 {
    1
}

#[test]
fn failed_managed_eviction_keeps_owned_maps_and_cached_payload() {
    let _guard = PRE_CACHE_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    reset_for_test();
    let mut world = acacia_ecs::World::new();
    install_test_data_bridge(&mut world, &["InputActionMapAsset"]);
    let payload = input_asset_payload("Gameplay", "gameplay", "first-action");
    assert_eq!(
        dispatch_input_asset(&mut world, "first", &payload, false),
        StatusCode::Ok
    );
    world.resource_mut::<DataDispatcher>().evict = Some(failing_evict_input);
    // SAFETY: `b"first"` is 5 readable UTF-8 bytes.
    let status = acacia_scripting_core::ffi::world_ptr::enter_world(&mut world, |_| unsafe {
        acacia_data_evict(b"first".as_ptr(), 5)
    })
    .expect("no world is bound");
    assert_eq!(status, StatusCode::InternalError);
    assert!(
        world
            .resource::<InputResource>()
            .action_maps
            .maps
            .contains_key("Gameplay")
    );
    assert_eq!(
        world
            .resource::<DataAssetStore>()
            .get("first")
            .unwrap()
            .payload,
        payload
    );
}
