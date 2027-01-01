//! The crate's one integration test binary: FFI-surface tests for the sprite
//! renderer component.
//!
//! Each test sets the thread-local World pointer, exercises the `extern "C"`
//! entry points exposed by `acacia_rendering2d_ffi::sprite_renderer`, and clears
//! the pointer on the way out so other tests start clean. One further test holds
//! the domain FFI contract: the export table names every `#[unsafe(no_mangle)]`
//! item this crate declares.

use std::path::Path;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Color, FilterMode, Vector2};
use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_render2d::engine::SPRITE_FILTER_OF_ATLAS;
use acacia_render2d::sprite_asset::Sprite;
use acacia_render2d::{SpriteDrawMode, SpriteRenderer};
use acacia_rendering2d_ffi::DOMAIN_FFI_EXPORTS;
use acacia_rendering2d_ffi::sprite_renderer::{
    acacia_sprite_renderer_get_color, acacia_sprite_renderer_get_draw_mode, acacia_sprite_renderer_get_filter_mode,
    acacia_sprite_renderer_get_flip_x, acacia_sprite_renderer_get_flip_y, acacia_sprite_renderer_get_material,
    acacia_sprite_renderer_get_size, acacia_sprite_renderer_get_sort_layer, acacia_sprite_renderer_get_sort_order,
    acacia_sprite_renderer_get_sprite, acacia_sprite_renderer_get_visible, acacia_sprite_renderer_last_error,
    acacia_sprite_renderer_set_draw_mode, acacia_sprite_renderer_set_filter_mode, acacia_sprite_renderer_set_flip_x,
    acacia_sprite_renderer_set_flip_y, acacia_sprite_renderer_set_material, acacia_sprite_renderer_set_size,
    acacia_sprite_renderer_set_sort_layer, acacia_sprite_renderer_set_sort_order, acacia_sprite_renderer_set_sprite,
    acacia_sprite_renderer_set_visible,
};
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands, take_commands,
};
use acacia_scripting_core::types::FfiVec2;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

mod color;

/// The sprite id `get_sprite` writes, or the status it fails with.
fn sprite_of(entity: FfiEntity) -> Result<[u8; 16], StatusCode> {
    let mut out = [0_u8; 16];
    match acacia_sprite_renderer_get_sprite(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

/// The colour `get_color` writes, or the status it fails with.
fn color_of(entity: FfiEntity) -> Result<Color, StatusCode> {
    let mut out = Color::CLEAR;
    match acacia_sprite_renderer_get_color(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

/// The sort layer `get_sort_layer` writes, or the status it fails with.
fn sort_layer_of(entity: FfiEntity) -> Result<u8, StatusCode> {
    let mut out = u8::MAX;
    match acacia_sprite_renderer_get_sort_layer(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

/// The sort order `get_sort_order` writes, or the status it fails with.
fn sort_order_of(entity: FfiEntity) -> Result<i16, StatusCode> {
    let mut out = i16::MIN;
    match acacia_sprite_renderer_get_sort_order(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

/// The bool sentinel every reader returns when the entity is dead, missing the
/// component, or no world pointer is installed.
const FFI_ERROR_BOOL: FfiBool = FfiBool(u8::MAX);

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
        let initial =
            acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::<Sprite>::new(initial_id));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        let new_id = AssetId::new();
        let new_bytes = *new_id.value().as_bytes();
        let status = acacia_sprite_renderer_set_sprite(entity, Some(&new_bytes));
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(sprite_of(entity), Ok(new_bytes));

        assert_eq!(
            acacia_sprite_renderer_set_sprite(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "asset_id_ptr: null pointer");
        assert_eq!(
            acacia_sprite_renderer_set_sprite(entity, Some(&[0; 16])),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "sprite id must not be empty");
        assert_eq!(
            acacia_sprite_renderer_get_sprite(entity, Out::null()),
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
        let new_bytes = *new_id.value().as_bytes();
        let status = acacia_sprite_renderer_set_sprite(entity, Some(&new_bytes));
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn set_flip_x_toggles_renderer_flag() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let initial =
            acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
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
    })
    .expect("no world is bound");
}

#[test]
fn set_flip_y_toggles_renderer_flag() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let initial =
            acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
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
    })
    .expect("no world is bound");
}

#[test]
fn set_flip_x_returns_component_not_found_for_entity_without_renderer() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_sprite_renderer_set_flip_x(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(acacia_sprite_renderer_get_flip_x(entity), FFI_ERROR_BOOL);
    })
    .expect("no world is bound");
}

#[test]
fn set_flip_y_returns_component_not_found_for_entity_without_renderer() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        let status = acacia_sprite_renderer_set_flip_y(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(acacia_sprite_renderer_get_flip_y(entity), FFI_ERROR_BOOL);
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
            acacia_sprite_renderer_set_flip_x(entity, invalid),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_sprite_renderer_set_flip_y(entity, invalid),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_sprite_renderer_set_visible(entity, invalid),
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
        let initial =
            acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(acacia_core::Entity::from(entity), initial));

        assert_eq!(acacia_sprite_renderer_get_visible(entity), FfiBool::TRUE);

        let status = acacia_sprite_renderer_set_visible(entity, FfiBool::FALSE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_sprite_renderer_get_visible(entity), FfiBool::FALSE);
        with_world_mut(|w| {
            let r = w
                .get_component::<SpriteRenderer>(acacia_core::Entity::from(entity))
                .expect("renderer present");
            assert!(!r.is_visible());
        });

        let status = acacia_sprite_renderer_set_visible(entity, FfiBool::TRUE);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_sprite_renderer_get_visible(entity), FfiBool::TRUE);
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
fn sort_layer_and_order_report_a_missing_component_and_a_null_out() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        assert_eq!(
            acacia_sprite_renderer_set_sort_layer(entity, 1),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_sprite_renderer_set_sort_order(entity, 1),
            StatusCode::ComponentNotFound
        );
        assert_eq!(sort_layer_of(entity), Err(StatusCode::ComponentNotFound));
        assert_eq!(sort_order_of(entity), Err(StatusCode::ComponentNotFound));
        let e = acacia_core::Entity::from(entity);
        let renderer =
            acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(e, renderer));
        assert_eq!(
            acacia_sprite_renderer_get_sort_layer(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_sprite_renderer_get_sort_order(entity, Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn sort_layer_and_order_round_trip_to_renderer_component() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let initial =
            acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(e, initial));

        assert_eq!(acacia_sprite_renderer_set_sort_layer(entity, 3), StatusCode::Ok);
        assert_eq!(acacia_sprite_renderer_set_sort_order(entity, i16::MIN), StatusCode::Ok);
        assert_eq!(sort_layer_of(entity), Ok(3));
        assert_eq!(sort_order_of(entity), Ok(i16::MIN));
        scope.with_mut(|world| {
            let renderer = world.get_component::<SpriteRenderer>(e).expect("renderer present");
            assert_eq!(renderer.sort_layer(), SortLayer::new(3));
            assert_eq!(renderer.sort_order(), SortOrder::new(i16::MIN));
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
        let initial =
            acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::<Sprite>::new(initial_id));
        with_world_mut(|w| w.add_component(e, initial));

        let next_id = AssetId::new();
        let next_bytes = *next_id.value().as_bytes();

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_sprite_renderer_set_sprite(entity, Some(&next_bytes)),
            StatusCode::Ok
        );
        assert_eq!(acacia_sprite_renderer_set_flip_x(entity, FfiBool::TRUE), StatusCode::Ok);
        assert_eq!(
            acacia_sprite_renderer_set_visible(entity, FfiBool::FALSE),
            StatusCode::Ok
        );
        assert_eq!(acacia_sprite_renderer_set_sort_layer(entity, 2), StatusCode::Ok);
        assert_eq!(acacia_sprite_renderer_set_sort_order(entity, 12), StatusCode::Ok);

        assert_eq!(sprite_of(entity), Ok(next_bytes));
        assert_eq!(acacia_sprite_renderer_get_flip_x(entity), FfiBool::TRUE);
        assert_eq!(acacia_sprite_renderer_get_visible(entity), FfiBool::FALSE);
        assert_eq!(sort_layer_of(entity), Ok(2));
        assert_eq!(sort_order_of(entity), Ok(12));

        scope.with_mut(|world| {
            let live = world.get_component::<SpriteRenderer>(e).expect("renderer present");
            assert_eq!(live.sprite().id(), initial_id);
            assert!(!live.flip_x());
            assert!(live.is_visible());
            assert_eq!(live.sort_layer(), SortLayer::new(0));
            assert_eq!(live.sort_order(), SortOrder::new(0));
        });

        end_script_overlay();
        assert!(
            acacia_rendering2d_ffi::overlays::overlay_get_sprite_renderer(e).is_none(),
            "overlay must be cleared after the script scope"
        );

        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let live = world.get_component::<SpriteRenderer>(e).expect("renderer present");
            assert_eq!(live.sprite().id(), next_id);
            assert!(live.flip_x());
            assert!(!live.is_visible());
            assert_eq!(live.sort_layer(), SortLayer::new(2));
            assert_eq!(live.sort_order(), SortOrder::new(12));
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn draw_mode_size_and_filter_mode_round_trip_and_validate() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let initial =
            acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(e, initial));

        let mut draw_mode = u8::MAX;
        assert_eq!(
            acacia_sprite_renderer_get_draw_mode(entity, Out::from(&mut draw_mode)),
            StatusCode::Ok
        );
        assert_eq!(draw_mode, SpriteDrawMode::Simple as u8);

        let mut size = FfiVec2 { x: -1.0, y: -1.0 };
        assert_eq!(
            acacia_sprite_renderer_get_size(entity, Out::from(&mut size)),
            StatusCode::Ok
        );
        assert_eq!((size.x, size.y), (1.0, 1.0));

        let mut filter_mode = u8::MAX;
        assert_eq!(
            acacia_sprite_renderer_get_filter_mode(entity, Out::from(&mut filter_mode)),
            StatusCode::Ok
        );
        assert_eq!(filter_mode, SPRITE_FILTER_OF_ATLAS);

        assert_eq!(
            acacia_sprite_renderer_set_draw_mode(entity, SpriteDrawMode::Sliced as u8),
            StatusCode::Ok
        );
        let target_size = FfiVec2 { x: 4.5, y: 2.25 };
        assert_eq!(
            acacia_sprite_renderer_set_size(entity, Some(&target_size)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_set_filter_mode(entity, FilterMode::Nearest as u8),
            StatusCode::Ok
        );
        assert_eq!(acacia_sprite_renderer_last_error(), u8::MAX);

        assert_eq!(
            acacia_sprite_renderer_get_draw_mode(entity, Out::from(&mut draw_mode)),
            StatusCode::Ok
        );
        assert_eq!(draw_mode, SpriteDrawMode::Sliced as u8);
        assert_eq!(
            acacia_sprite_renderer_get_size(entity, Out::from(&mut size)),
            StatusCode::Ok
        );
        assert_eq!((size.x, size.y), (4.5, 2.25));
        assert_eq!(
            acacia_sprite_renderer_get_filter_mode(entity, Out::from(&mut filter_mode)),
            StatusCode::Ok
        );
        assert_eq!(filter_mode, FilterMode::Nearest as u8);

        // Invalid enum values and null pointers fail without setting InvalidSize ordinal.
        assert_eq!(
            acacia_sprite_renderer_set_draw_mode(entity, 99),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_sprite_renderer_last_error(), u8::MAX);
        assert_eq!(
            acacia_sprite_renderer_set_filter_mode(entity, 99),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_sprite_renderer_last_error(), u8::MAX);
        assert_eq!(
            acacia_sprite_renderer_set_size(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_sprite_renderer_last_error(), u8::MAX);
        assert_eq!(
            acacia_sprite_renderer_get_draw_mode(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_sprite_renderer_get_size(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_sprite_renderer_get_filter_mode(entity, Out::null()),
            StatusCode::InvalidArgument
        );

        // Invalid sizes report SpriteRendererError::InvalidSize ordinal 0 and preserve previous size.
        for bad in [
            FfiVec2 { x: -1.0, y: 1.0 },
            FfiVec2 { x: 1.0, y: -0.01 },
            FfiVec2 { x: f32::NAN, y: 1.0 },
            FfiVec2 {
                x: 1.0,
                y: f32::INFINITY,
            },
        ] {
            assert_eq!(
                acacia_sprite_renderer_set_size(entity, Some(&bad)),
                StatusCode::InvalidArgument
            );
            assert_eq!(acacia_sprite_renderer_last_error(), 0);
        }

        scope.with_mut(|world| {
            let r = world.get_component::<SpriteRenderer>(e).expect("renderer present");
            assert_eq!(r.draw_mode(), SpriteDrawMode::Sliced);
            assert_eq!(r.size(), Vector2::new(4.5, 2.25));
            assert_eq!(r.filter_mode(), Some(FilterMode::Nearest));
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn deferred_draw_mode_size_and_filter_mode_read_through_and_reject_invalid() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let initial =
            acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(e, initial));

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_sprite_renderer_set_draw_mode(entity, SpriteDrawMode::Tiled as u8),
            StatusCode::Ok
        );
        let ok_size = FfiVec2 { x: 6.0, y: 3.0 };
        assert_eq!(acacia_sprite_renderer_set_size(entity, Some(&ok_size)), StatusCode::Ok);
        assert_eq!(
            acacia_sprite_renderer_set_filter_mode(entity, FilterMode::Linear as u8),
            StatusCode::Ok
        );

        // Rejected deferred write records error ordinal and leaves overlay + queue intact.
        let bad_size = FfiVec2 { x: -2.0, y: 3.0 };
        assert_eq!(
            acacia_sprite_renderer_set_size(entity, Some(&bad_size)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_sprite_renderer_last_error(), 0);

        let mut draw_mode = u8::MAX;
        let mut size = FfiVec2 { x: 0.0, y: 0.0 };
        let mut filter_mode = u8::MAX;
        assert_eq!(
            acacia_sprite_renderer_get_draw_mode(entity, Out::from(&mut draw_mode)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_get_size(entity, Out::from(&mut size)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_get_filter_mode(entity, Out::from(&mut filter_mode)),
            StatusCode::Ok
        );
        assert_eq!(draw_mode, SpriteDrawMode::Tiled as u8);
        assert_eq!((size.x, size.y), (6.0, 3.0));
        assert_eq!(filter_mode, FilterMode::Linear as u8);

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);

        scope.with_mut(|world| {
            let r = world.get_component::<SpriteRenderer>(e).expect("renderer present");
            assert_eq!(r.draw_mode(), SpriteDrawMode::Tiled);
            assert_eq!(r.size(), Vector2::new(6.0, 3.0));
            assert_eq!(r.filter_mode(), Some(FilterMode::Linear));
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn set_and_get_material_round_trip_clear_and_defer() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let missing = acacia_entity_create();
        let mat_a = AssetId::new();
        let mat_a_bytes = *mat_a.value().as_bytes();
        let mat_b = AssetId::new();
        let mat_b_bytes = *mat_b.value().as_bytes();
        let mut out = [0xFF_u8; 16];

        assert_eq!(
            acacia_sprite_renderer_set_material(missing, Some(&mat_a_bytes)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_sprite_renderer_get_material(missing, Out::from(&mut out)),
            StatusCode::ComponentNotFound
        );

        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        let initial =
            acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::<Sprite>::new(AssetId::new()));
        with_world_mut(|w| w.add_component(e, initial));

        // Null pointer checks.
        assert_eq!(
            acacia_sprite_renderer_set_material(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_sprite_renderer_get_material(entity, Out::null()),
            StatusCode::InvalidArgument
        );

        // Default unset reads as 16 zero bytes.
        assert_eq!(
            acacia_sprite_renderer_get_material(entity, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out, [0_u8; 16]);

        // Set immediate, read back, then clear with 16 zero bytes.
        assert_eq!(
            acacia_sprite_renderer_set_material(entity, Some(&mat_a_bytes)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_get_material(entity, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out, mat_a_bytes);
        scope.with_mut(|world| {
            let r = world.get_component::<SpriteRenderer>(e).expect("renderer present");
            assert_eq!(r.material().map(|h| h.id()), Some(mat_a));
        });

        assert_eq!(
            acacia_sprite_renderer_set_material(entity, Some(&[0_u8; 16])),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_get_material(entity, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out, [0_u8; 16]);
        scope.with_mut(|world| {
            let r = world.get_component::<SpriteRenderer>(e).expect("renderer present");
            assert!(r.material().is_none());
        });

        // Deferred set, read-through, flush, then deferred clear and flush.
        enter_deferred();
        begin_script_overlay();
        assert_eq!(
            acacia_sprite_renderer_set_material(entity, Some(&mat_b_bytes)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_get_material(entity, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out, mat_b_bytes);
        scope.with_mut(|world| {
            let r = world.get_component::<SpriteRenderer>(e).expect("renderer present");
            assert!(r.material().is_none());
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            let r = world.get_component::<SpriteRenderer>(e).expect("renderer present");
            assert_eq!(r.material().map(|h| h.id()), Some(mat_b));
        });

        enter_deferred();
        begin_script_overlay();
        assert_eq!(
            acacia_sprite_renderer_set_material(entity, Some(&[0_u8; 16])),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_get_material(entity, Out::from(&mut out)),
            StatusCode::Ok
        );
        assert_eq!(out, [0_u8; 16]);
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            let r = world.get_component::<SpriteRenderer>(e).expect("renderer present");
            assert!(r.material().is_none());
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}
