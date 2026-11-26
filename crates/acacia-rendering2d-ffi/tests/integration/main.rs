//! The crate's one integration test binary: FFI-surface tests for the sprite
//! renderer component.
//!
//! Each test sets the thread-local World pointer, exercises the `extern "C"`
//! entry points exposed by `acacia_rendering2d_ffi::sprite_renderer`, and clears
//! the pointer on the way out so other tests start clean. One further test holds
//! the domain FFI contract: the export table names every `#[unsafe(no_mangle)]`
//! item this crate declares.

use std::path::Path;

use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_render2d::SpriteRenderer;
use acacia_render2d::sprite_asset::Sprite;
use acacia_rendering2d_ffi::DOMAIN_FFI_EXPORTS;
use acacia_rendering2d_ffi::sprite_renderer::{
    acacia_render2d_sprite_renderer_get_color, acacia_render2d_sprite_renderer_get_flip_x,
    acacia_render2d_sprite_renderer_get_flip_y, acacia_render2d_sprite_renderer_get_sorting_order,
    acacia_render2d_sprite_renderer_get_sprite, acacia_render2d_sprite_renderer_get_visible,
    acacia_render2d_sprite_renderer_set_flip_x, acacia_render2d_sprite_renderer_set_flip_y,
    acacia_render2d_sprite_renderer_set_sorting_order, acacia_render2d_sprite_renderer_set_sprite,
    acacia_render2d_sprite_renderer_set_visible,
};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
    take_commands,
};
use acacia_scripting_core::types::FfiColor;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

mod color;

mod lifecycle;

/// The sprite id `get_sprite` writes, or the status it fails with.
fn sprite_of(entity: FfiEntity) -> Result<[u8; 16], StatusCode> {
    let mut out = [0_u8; 16];
    match acacia_render2d_sprite_renderer_get_sprite(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

/// The colour `get_color` writes, or the status it fails with.
fn color_of(entity: FfiEntity) -> Result<FfiColor, StatusCode> {
    let mut out = FfiColor {
        r: -1.0,
        g: -1.0,
        b: -1.0,
        a: -1.0,
    };
    match acacia_render2d_sprite_renderer_get_color(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

/// The bool sentinel every reader returns when the entity is dead, missing the
/// component, or no world pointer is installed.
const FFI_ERROR_BOOL: FfiBool = FfiBool(u8::MAX);
/// The `i32` sentinel the sorting-order reader returns in the same cases.
const FFI_ERROR_I32: i32 = i32::MIN;

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[unsafe(no_mangle)]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-rendering2d-ffi sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered rendering2d FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "acacia-rendering2d-ffi");
}

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    let _ = take_commands();
}

#[test]
fn set_sprite_updates_handle_on_existing_component() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let initial_id = AssetId::new();
        let initial = SpriteRenderer::new(acacia_loader::Handle::<Sprite>::new(initial_id));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        let new_id = AssetId::new();
        let new_bytes = *new_id.uuid().as_bytes();
        let status = acacia_render2d_sprite_renderer_set_sprite(entity, Some(&new_bytes));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(sprite_of(entity), Ok(new_bytes));

        assert_eq!(
            acacia_render2d_sprite_renderer_set_sprite(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "asset_id_ptr: null pointer");
        assert_eq!(
            acacia_render2d_sprite_renderer_set_sprite(entity, Some(&[0; 16])),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "sprite id must not be empty");
        assert_eq!(
            acacia_render2d_sprite_renderer_get_sprite(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_asset_id_ptr: null pointer");
        assert_eq!(sprite_of(entity), Ok(new_bytes));
    })
    .expect("no world is bound");
}

#[test]
fn set_sprite_returns_component_not_found_for_entity_without_renderer() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let new_id = AssetId::new();
        let new_bytes = *new_id.uuid().as_bytes();
        let status = acacia_render2d_sprite_renderer_set_sprite(entity, Some(&new_bytes));
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn set_flip_x_toggles_renderer_flag() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let initial = SpriteRenderer::new(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        let status = acacia_render2d_sprite_renderer_set_flip_x(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_x(entity),
            FfiBool::TRUE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_y(entity),
            FfiBool::FALSE
        );
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(r.flip_x());
            assert!(!r.flip_y());
        });

        let status = acacia_render2d_sprite_renderer_set_flip_x(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_x(entity),
            FfiBool::FALSE
        );
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(!r.flip_x());
        });
    })
    .expect("no world is bound");
}

#[test]
fn set_flip_y_toggles_renderer_flag() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let initial = SpriteRenderer::new(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        let status = acacia_render2d_sprite_renderer_set_flip_y(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_y(entity),
            FfiBool::TRUE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_x(entity),
            FfiBool::FALSE
        );
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(r.flip_y());
            assert!(!r.flip_x());
        });
    })
    .expect("no world is bound");
}

#[test]
fn set_flip_x_returns_component_not_found_for_entity_without_renderer() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_render2d_sprite_renderer_set_flip_x(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_x(entity),
            FFI_ERROR_BOOL
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_flip_y_returns_component_not_found_for_entity_without_renderer() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_render2d_sprite_renderer_set_flip_y(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_y(entity),
            FFI_ERROR_BOOL
        );
    })
    .expect("no world is bound");
}

#[test]
fn sprite_renderer_bool_setters_reject_invalid_bytes() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let invalid = FfiBool(2);

        assert_eq!(
            acacia_render2d_sprite_renderer_set_flip_x(entity, invalid),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_set_flip_y(entity, invalid),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_set_visible(entity, invalid),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn set_visible_toggles_renderer_flag() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let initial = SpriteRenderer::new(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        assert_eq!(
            acacia_render2d_sprite_renderer_get_visible(entity),
            FfiBool::TRUE
        );

        let status = acacia_render2d_sprite_renderer_set_visible(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_render2d_sprite_renderer_get_visible(entity),
            FfiBool::FALSE
        );
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(!r.is_visible());
        });

        let status = acacia_render2d_sprite_renderer_set_visible(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_render2d_sprite_renderer_get_visible(entity),
            FfiBool::TRUE
        );
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(r.is_visible());
        });
    })
    .expect("no world is bound");
}

#[test]
fn sorting_order_rejects_out_of_range_and_getter_reports_missing_component() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_render2d_sprite_renderer_set_sorting_order(entity, i16::MAX as i32 + 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_set_sorting_order(entity, i16::MIN as i32 - 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_sorting_order(entity),
            FFI_ERROR_I32
        );
    })
    .expect("no world is bound");
}

#[test]
fn sorting_order_round_trips_to_renderer_component() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let initial = SpriteRenderer::new(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(e, initial));

        assert_eq!(
            acacia_render2d_sprite_renderer_set_sorting_order(entity, 25),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_sorting_order(entity),
            25
        );
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .get_component::<SpriteRenderer>(e)
                    .expect("renderer present")
                    .order_in_layer,
                25
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn deferred_sprite_renderer_read_through_and_flush() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let initial_id = AssetId::new();
        let initial = SpriteRenderer::new(acacia_loader::Handle::<Sprite>::new(initial_id));
        with_world_mut(|w| w.add_component(e, initial));

        let next_id = AssetId::new();
        let next_bytes = *next_id.uuid().as_bytes();

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_render2d_sprite_renderer_set_sprite(entity, Some(&next_bytes)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_set_flip_x(entity, FfiBool::TRUE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_set_visible(entity, FfiBool::FALSE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_set_sorting_order(entity, 12),
            StatusCode::Ok
        );

        assert_eq!(sprite_of(entity), Ok(next_bytes));
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_x(entity),
            FfiBool::TRUE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_visible(entity),
            FfiBool::FALSE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_sorting_order(entity),
            12
        );

        scope.with_mut(|world| {
            let live = world
                .get_component::<SpriteRenderer>(e)
                .expect("renderer present");
            assert_eq!(live.sprite.id(), initial_id);
            assert!(!live.flip_x());
            assert!(live.is_visible());
            assert_eq!(live.order_in_layer, 0);
        });

        end_script_overlay();
        assert!(
            acacia_scripting_core::script_commands::overlay_get_sprite_renderer(e).is_none(),
            "overlay must be cleared after the script scope"
        );

        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let live = world
                .get_component::<SpriteRenderer>(e)
                .expect("renderer present");
            assert_eq!(live.sprite.id(), next_id);
            assert!(live.flip_x());
            assert!(!live.is_visible());
            assert_eq!(live.order_in_layer, 12);
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}
