//! FFI exports for the `SpriteRenderer` 2D component.
//!
//! Scripts use `acacia_sprite_renderer_set_sprite` to swap the displayed
//! sprite each frame (the typical animation-driven path). The setter routes
//! through the world's [`AssetServer`] so the component's
//! `Handle<Sprite>` is tracked by the asset server's reference graph, the
//! same way other handle-resolving FFIs work.

use acacia_core::AssetId;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};
use acacia_sprite::sprite_asset::Sprite;
use acacia_sprite::{SpriteRenderer, FLAG_FLIP_X, FLAG_FLIP_Y};

unsafe fn asset_id_from_ptr(asset_id_ptr: *const u8) -> Option<AssetId> {
    if asset_id_ptr.is_null() {
        set_last_error("null sprite id pointer");
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    Some(AssetId::from_uuid(uuid::Uuid::from_bytes(
        bytes.try_into().unwrap(),
    )))
}

unsafe fn copy_uuid_bytes(uuid_bytes: &[u8; 16], out_ptr: *mut u8) {
    unsafe {
        std::ptr::copy_nonoverlapping(uuid_bytes.as_ptr(), out_ptr, 16);
    }
}

/// Replace the `Sprite` handle on an entity's `SpriteRenderer` component.
///
/// The sprite id is resolved through the world's [`AssetServer`] so the new
/// handle is tracked by the same reference graph as everything else loaded
/// through the catalog.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_sprite_renderer_set_sprite(
    entity: FfiEntity,
    asset_id_ptr: *const u8,
) -> StatusCode {
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world.get_component::<SpriteRenderer>(e).is_none() {
            set_last_error("entity has no SpriteRenderer");
            return StatusCode::ComponentNotFound;
        }

        // Resolve through the AssetServer so the new handle participates in
        // the catalog's reference graph. When no AssetServer resource is in
        // the world (e.g. unit-test contexts) fall back to a bare handle so
        // direct-construction tests still work.
        let handle = match world.get_resource::<AssetServer>() {
            Some(server) => server.load::<Sprite>(id),
            None => acacia_loader::Handle::<Sprite>::new(id),
        };

        if let Some(renderer) = world.get_component_mut::<SpriteRenderer>(e) {
            renderer.sprite = handle;
            StatusCode::Ok
        } else {
            set_last_error("entity has no SpriteRenderer");
            StatusCode::ComponentNotFound
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Copy the current `Sprite` asset id off the renderer into a 16-byte UUID
/// buffer.
///
/// # Safety
///
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_sprite_renderer_get_sprite(
    entity: FfiEntity,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() {
        set_last_error("null sprite id output");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(renderer) = world.get_component::<SpriteRenderer>(e) else {
            set_last_error("entity has no SpriteRenderer");
            return StatusCode::ComponentNotFound;
        };
        unsafe {
            copy_uuid_bytes(renderer.sprite.id().uuid().as_bytes(), out_asset_id_ptr);
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Set the horizontal flip flag on an entity's `SpriteRenderer` component.
///
/// `flip` is treated as a boolean (`FfiBool::TRUE` = flipped). The renderer's
/// world anchor is unchanged — only the sprite UVs swap — so child entities
/// and physics colliders stay put. Mirrors the C# setter
/// `SpriteRenderer.FlipX = ...`.
#[no_mangle]
pub extern "C" fn acacia_sprite_renderer_set_flip_x(
    entity: FfiEntity,
    flip: FfiBool,
) -> StatusCode {
    let flip = bool::from(flip);
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(renderer) = world.get_component_mut::<SpriteRenderer>(e) else {
            set_last_error("entity has no SpriteRenderer");
            return StatusCode::ComponentNotFound;
        };
        renderer.flags.set(FLAG_FLIP_X, flip);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the horizontal flip flag from an entity's `SpriteRenderer` component.
///
/// Returns `FfiBool::FALSE` if the entity is dead, missing the component, or
/// no world pointer is installed.
#[no_mangle]
pub extern "C" fn acacia_sprite_renderer_get_flip_x(entity: FfiEntity) -> FfiBool {
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return FfiBool::FALSE;
        }
        let Some(renderer) = world.get_component::<SpriteRenderer>(e) else {
            set_last_error("entity has no SpriteRenderer");
            return FfiBool::FALSE;
        };
        FfiBool::from(renderer.flip_x())
    }) {
        Some(value) => value,
        None => {
            set_last_error("no world pointer set");
            FfiBool::FALSE
        }
    }
}

/// Set the vertical flip flag on an entity's `SpriteRenderer` component.
///
/// Same semantics as [`acacia_sprite_renderer_set_flip_x`] — mirrors the C#
/// setter `SpriteRenderer.FlipY = ...`.
#[no_mangle]
pub extern "C" fn acacia_sprite_renderer_set_flip_y(
    entity: FfiEntity,
    flip: FfiBool,
) -> StatusCode {
    let flip = bool::from(flip);
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(renderer) = world.get_component_mut::<SpriteRenderer>(e) else {
            set_last_error("entity has no SpriteRenderer");
            return StatusCode::ComponentNotFound;
        };
        renderer.flags.set(FLAG_FLIP_Y, flip);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the vertical flip flag from an entity's `SpriteRenderer` component.
///
/// Returns `FfiBool::FALSE` if the entity is dead, missing the component, or
/// no world pointer is installed.
#[no_mangle]
pub extern "C" fn acacia_sprite_renderer_get_flip_y(entity: FfiEntity) -> FfiBool {
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return FfiBool::FALSE;
        }
        let Some(renderer) = world.get_component::<SpriteRenderer>(e) else {
            set_last_error("entity has no SpriteRenderer");
            return FfiBool::FALSE;
        };
        FfiBool::from(renderer.flip_y())
    }) {
        Some(value) => value,
        None => {
            set_last_error("no world pointer set");
            FfiBool::FALSE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_sprite::sprite_asset::Sprite;
    use acacia_sprite::SpriteRenderer;

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<SpriteRenderer>("SpriteRenderer");
        world
    }

    #[test]
    fn set_sprite_updates_handle_on_existing_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let initial_id = AssetId::new();
        let initial = SpriteRenderer::new(acacia_loader::Handle::<Sprite>::new(initial_id));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        let new_id = AssetId::new();
        let new_bytes = *new_id.uuid().as_bytes();
        let status = unsafe { acacia_sprite_renderer_set_sprite(entity, new_bytes.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = [0u8; 16];
        let status = unsafe { acacia_sprite_renderer_get_sprite(entity, out.as_mut_ptr()) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, new_bytes);

        clear_world_ptr();
    }

    #[test]
    fn set_sprite_returns_component_not_found_for_entity_without_renderer() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let new_id = AssetId::new();
        let new_bytes = *new_id.uuid().as_bytes();
        let status = unsafe { acacia_sprite_renderer_set_sprite(entity, new_bytes.as_ptr()) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn set_flip_x_toggles_renderer_flag() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let initial = SpriteRenderer::new(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        let status = acacia_sprite_renderer_set_flip_x(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_sprite_renderer_get_flip_x(entity), FfiBool::TRUE);
        assert_eq!(acacia_sprite_renderer_get_flip_y(entity), FfiBool::FALSE);
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(r.flip_x());
            assert!(!r.flip_y());
        });

        let status = acacia_sprite_renderer_set_flip_x(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_sprite_renderer_get_flip_x(entity), FfiBool::FALSE);
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(!r.flip_x());
        });

        clear_world_ptr();
    }

    #[test]
    fn set_flip_y_toggles_renderer_flag() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let initial = SpriteRenderer::new(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        let status = acacia_sprite_renderer_set_flip_y(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_sprite_renderer_get_flip_y(entity), FfiBool::TRUE);
        assert_eq!(acacia_sprite_renderer_get_flip_x(entity), FfiBool::FALSE);
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(r.flip_y());
            assert!(!r.flip_x());
        });

        clear_world_ptr();
    }

    #[test]
    fn set_flip_x_returns_component_not_found_for_entity_without_renderer() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_sprite_renderer_set_flip_x(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(acacia_sprite_renderer_get_flip_x(entity), FfiBool::FALSE);

        clear_world_ptr();
    }

    #[test]
    fn set_flip_y_returns_component_not_found_for_entity_without_renderer() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_sprite_renderer_set_flip_y(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(acacia_sprite_renderer_get_flip_y(entity), FfiBool::FALSE);

        clear_world_ptr();
    }
}
