//! FFI exports for the `SpriteRenderer2D` 2D component.
//!
//! Scripts use `acacia_render2d_sprite_renderer2d_set_sprite` to swap the displayed
//! sprite each frame (the typical animation-driven path). The setter routes
//! through the world's [`AssetServer`] so the component's
//! `Handle<Sprite>` is tracked by the asset server's reference graph, the
//! same way other handle-resolving FFIs work.

use acacia_core::AssetId;
use acacia_loader::AssetServer;
use acacia_render2d::sprite_asset::Sprite;
use acacia_render2d::SpriteRenderer2D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBool, StatusCode};

pub(super) const FFI_ERROR_BOOL: FfiBool = FfiBool(u8::MAX);
pub(super) const FFI_ERROR_I32: i32 = i32::MIN;

pub(super) unsafe fn asset_id_from_ptr(asset_id_ptr: *const u8) -> Option<AssetId> {
    if asset_id_ptr.is_null() {
        set_last_error("null sprite id pointer");
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    Some(AssetId::from_uuid(uuid::Uuid::from_bytes(
        bytes.try_into().unwrap(),
    )))
}

pub(super) fn bool_from_ffi(value: FfiBool, name: &str) -> Result<bool, StatusCode> {
    match value.0 {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            set_last_error(&format!("{name} must be 0 or 1"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

pub(super) unsafe fn copy_uuid_bytes(uuid_bytes: &[u8; 16], out_ptr: *mut u8) {
    unsafe {
        std::ptr::copy_nonoverlapping(uuid_bytes.as_ptr(), out_ptr, 16);
    }
}

fn sprite_handle(world: &acacia_ecs::World, id: AssetId) -> acacia_loader::Handle<Sprite> {
    match world.get_resource::<AssetServer>() {
        Some(server) => server.load::<Sprite>(id),
        None => acacia_loader::Handle::<Sprite>::new(id),
    }
}

pub(crate) fn write_sprite_renderer_sprite(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    sprite: AssetId,
) {
    let handle = sprite_handle(world, sprite);
    if let Some(renderer) = world.get_component_mut::<SpriteRenderer2D>(entity) {
        renderer.sprite = handle;
    }
}

mod properties;
mod sprite;

pub use properties::{
    acacia_render2d_sprite_renderer2d_get_flip_x, acacia_render2d_sprite_renderer2d_get_flip_y,
    acacia_render2d_sprite_renderer2d_get_sorting_order,
    acacia_render2d_sprite_renderer2d_get_visible, acacia_render2d_sprite_renderer2d_set_flip_x,
    acacia_render2d_sprite_renderer2d_set_flip_y,
    acacia_render2d_sprite_renderer2d_set_sorting_order,
    acacia_render2d_sprite_renderer2d_set_visible,
};
pub use sprite::{
    acacia_render2d_sprite_renderer2d_get_sprite, acacia_render2d_sprite_renderer2d_set_sprite,
};

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_render2d::sprite_asset::Sprite;
    use acacia_render2d::SpriteRenderer2D;
    use acacia_scripting_core::ffi::access::write_world as with_world_mut;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred,
    };

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<SpriteRenderer2D>("SpriteRenderer2D");
        world
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = crate::domain_commands::take_domain_commands();
    }

    #[test]
    fn set_sprite_updates_handle_on_existing_component() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();

        let initial_id = AssetId::new();
        let initial = SpriteRenderer2D::new(acacia_loader::Handle::<Sprite>::new(initial_id));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        let new_id = AssetId::new();
        let new_bytes = *new_id.uuid().as_bytes();
        let status =
            unsafe { acacia_render2d_sprite_renderer2d_set_sprite(entity, new_bytes.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        let mut out = [0u8; 16];
        let status =
            unsafe { acacia_render2d_sprite_renderer2d_get_sprite(entity, out.as_mut_ptr()) };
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
        let status =
            unsafe { acacia_render2d_sprite_renderer2d_set_sprite(entity, new_bytes.as_ptr()) };
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn set_flip_x_toggles_renderer_flag() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let initial = SpriteRenderer2D::new(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        let status = acacia_render2d_sprite_renderer2d_set_flip_x(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_flip_x(entity),
            FfiBool::TRUE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_flip_y(entity),
            FfiBool::FALSE
        );
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer2D>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(r.flip_x());
            assert!(!r.flip_y());
        });

        let status = acacia_render2d_sprite_renderer2d_set_flip_x(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_flip_x(entity),
            FfiBool::FALSE
        );
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer2D>(acacia_core::Entity::from(entity))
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
        let initial = SpriteRenderer2D::new(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        let status = acacia_render2d_sprite_renderer2d_set_flip_y(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_flip_y(entity),
            FfiBool::TRUE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_flip_x(entity),
            FfiBool::FALSE
        );
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer2D>(acacia_core::Entity::from(entity))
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
        let status = acacia_render2d_sprite_renderer2d_set_flip_x(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_flip_x(entity),
            FFI_ERROR_BOOL
        );

        clear_world_ptr();
    }

    #[test]
    fn set_flip_y_returns_component_not_found_for_entity_without_renderer() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_render2d_sprite_renderer2d_set_flip_y(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_flip_y(entity),
            FFI_ERROR_BOOL
        );

        clear_world_ptr();
    }

    #[test]
    fn sprite_renderer_bool_setters_reject_invalid_bytes() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let invalid = FfiBool(2);

        assert_eq!(
            acacia_render2d_sprite_renderer2d_set_flip_x(entity, invalid),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_set_flip_y(entity, invalid),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_set_visible(entity, invalid),
            StatusCode::InvalidArgument
        );

        clear_world_ptr();
    }

    #[test]
    fn set_visible_toggles_renderer_flag() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let initial = SpriteRenderer2D::new(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_visible(entity),
            FfiBool::TRUE
        );

        let status = acacia_render2d_sprite_renderer2d_set_visible(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_visible(entity),
            FfiBool::FALSE
        );
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer2D>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(!r.is_visible());
        });

        let status = acacia_render2d_sprite_renderer2d_set_visible(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_visible(entity),
            FfiBool::TRUE
        );
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer2D>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(r.is_visible());
        });

        clear_world_ptr();
    }

    #[test]
    fn sorting_order_rejects_out_of_range_and_getter_reports_missing_component() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        assert_eq!(
            acacia_render2d_sprite_renderer2d_set_sorting_order(entity, i16::MAX as i32 + 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_set_sorting_order(entity, i16::MIN as i32 - 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_sorting_order(entity),
            FFI_ERROR_I32
        );

        clear_world_ptr();
    }

    #[test]
    fn sorting_order_round_trips_to_renderer_component() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let initial = SpriteRenderer2D::new(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(e, initial));

        assert_eq!(
            acacia_render2d_sprite_renderer2d_set_sorting_order(entity, 25),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_sorting_order(entity),
            25
        );
        assert_eq!(
            world
                .get_component::<SpriteRenderer2D>(e)
                .expect("renderer present")
                .order_in_layer,
            25
        );

        clear_world_ptr();
    }

    #[test]
    fn deferred_sprite_renderer_read_through_and_flush() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let initial_id = AssetId::new();
        let initial = SpriteRenderer2D::new(acacia_loader::Handle::<Sprite>::new(initial_id));
        with_world_mut(|w| w.add_component(e, initial));

        let next_id = AssetId::new();
        let next_bytes = *next_id.uuid().as_bytes();

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer2d_set_sprite(entity, next_bytes.as_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_set_flip_x(entity, FfiBool::TRUE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_set_visible(entity, FfiBool::FALSE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_set_sorting_order(entity, 12),
            StatusCode::Ok
        );

        let mut out = [0u8; 16];
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer2d_get_sprite(entity, out.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(out, next_bytes);
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_flip_x(entity),
            FfiBool::TRUE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_visible(entity),
            FfiBool::FALSE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer2d_get_sorting_order(entity),
            12
        );

        let live = world
            .get_component::<SpriteRenderer2D>(e)
            .expect("renderer present");
        assert_eq!(live.sprite.id(), initial_id);
        assert!(!live.flip_x());
        assert!(live.is_visible());
        assert_eq!(live.order_in_layer, 0);

        end_script_overlay();
        assert!(
            acacia_scripting_core::script_commands::overlay_get_sprite_renderer(e).is_none(),
            "overlay must be cleared after the script scope"
        );

        exit_deferred();
        crate::domain_commands::flush_domain_commands(&mut world);

        let live = world
            .get_component::<SpriteRenderer2D>(e)
            .expect("renderer present");
        assert_eq!(live.sprite.id(), next_id);
        assert!(live.flip_x());
        assert!(!live.is_visible());
        assert_eq!(live.order_in_layer, 12);

        clear_world_ptr();
        reset_dispatch_state();
    }
}
