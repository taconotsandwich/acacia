use super::*;
use acacia_core::AssetId;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_render2d::{SpriteMaskInteraction, SpriteRenderer};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands, take_commands,
};
use acacia_scripting_ffi::ffi::component_probe::managed_component_exists;

use crate::sprite_renderer::{
    acacia_sprite_renderer_get_mask_interaction, acacia_sprite_renderer_set_mask_interaction,
};

fn setup() -> World {
    exit_deferred();
    end_script_overlay();
    let _ = take_commands();

    crate::register();
    let mut world = World::new();
    world.register_component::<SpriteMask>("SpriteMask");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world
}

#[test]
fn immediate_and_deferred_sprite_mask_and_renderer_mask_interaction() {
    let mut world = setup();
    let entity = world.spawn();
    let ffi_entity = FfiEntity::from(entity);
    let sprite_a_id = AssetId::new();
    let sprite_a = *sprite_a_id.value().as_bytes();
    let sprite_b = *AssetId::new().value().as_bytes();
    let nil = [0_u8; 16];

    enter_world(&mut world, |scope| {
        let mut out_id = [0_u8; 16];
        assert_eq!(
            acacia_sprite_mask_get_sprite(ffi_entity, Out::from(&mut out_id)),
            StatusCode::ComponentNotFound
        );
        scope.with_mut(|w| {
            w.add_component(
                entity,
                acacia_render2d::engine::sprite_mask_from_handle(acacia_loader::Handle::new(sprite_a_id)),
            );
            assert_eq!(managed_component_exists(w, entity, 89), Some(true));
        });
        assert_eq!(acacia_sprite_mask_last_error(), SPRITE_MASK_NO_ERROR);

        let mut cutoff = 0.0_f32;
        let mut active = 1_u8;
        let mut fl = 9_u8;
        let mut fo = 9_i16;
        let mut bl = 9_u8;
        let mut bo = 9_i16;
        assert_eq!(
            acacia_sprite_mask_get_sprite(ffi_entity, Out::from(&mut out_id)),
            StatusCode::Ok
        );
        assert_eq!(out_id, sprite_a);
        assert_eq!(
            acacia_sprite_mask_get_alpha_cutoff(ffi_entity, Out::from(&mut cutoff)),
            StatusCode::Ok
        );
        assert_eq!(cutoff, 0.5);
        assert_eq!(
            acacia_sprite_mask_get_is_custom_range_active(ffi_entity, Out::from(&mut active)),
            StatusCode::Ok
        );
        assert_eq!(active, 0);

        assert_eq!(
            acacia_sprite_mask_set_sprite(ffi_entity, Some(&sprite_b)),
            StatusCode::Ok
        );
        assert_eq!(acacia_sprite_mask_set_alpha_cutoff(ffi_entity, 0.25), StatusCode::Ok);
        assert_eq!(
            acacia_sprite_mask_set_is_custom_range_active(ffi_entity, FfiBool(1)),
            StatusCode::Ok
        );
        assert_eq!(acacia_sprite_mask_set_front_sort_layer(ffi_entity, 5), StatusCode::Ok);
        assert_eq!(acacia_sprite_mask_set_front_sort_order(ffi_entity, 20), StatusCode::Ok);
        assert_eq!(acacia_sprite_mask_set_back_sort_layer(ffi_entity, 2), StatusCode::Ok);
        assert_eq!(acacia_sprite_mask_set_back_sort_order(ffi_entity, -10), StatusCode::Ok);

        // Invalid cutoff records error ordinal 0 and preserves previous value.
        assert_eq!(
            acacia_sprite_mask_set_alpha_cutoff(ffi_entity, 1.5),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_sprite_mask_last_error(), 0);
        assert_eq!(
            acacia_sprite_mask_set_alpha_cutoff(ffi_entity, f32::NAN),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_sprite_mask_last_error(), 0);
        assert_eq!(
            acacia_sprite_mask_set_is_custom_range_active(ffi_entity, FfiBool(2)),
            StatusCode::InvalidArgument
        );

        assert_eq!(
            acacia_sprite_mask_get_sprite(ffi_entity, Out::from(&mut out_id)),
            StatusCode::Ok
        );
        assert_eq!(out_id, sprite_b);
        assert_eq!(
            acacia_sprite_mask_get_alpha_cutoff(ffi_entity, Out::from(&mut cutoff)),
            StatusCode::Ok
        );
        assert_eq!(cutoff, 0.25);
        assert_eq!(
            acacia_sprite_mask_get_is_custom_range_active(ffi_entity, Out::from(&mut active)),
            StatusCode::Ok
        );
        assert_eq!(active, 1);
        assert_eq!(
            acacia_sprite_mask_get_front_sort_layer(ffi_entity, Out::from(&mut fl)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_mask_get_front_sort_order(ffi_entity, Out::from(&mut fo)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_mask_get_back_sort_layer(ffi_entity, Out::from(&mut bl)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_mask_get_back_sort_order(ffi_entity, Out::from(&mut bo)),
            StatusCode::Ok
        );
        assert_eq!((fl, fo, bl, bo), (5, 20, 2, -10));

        // SpriteRenderer mask interaction immediate round-trip & validation.
        scope.with_mut(|w| {
            w.add_component(
                entity,
                acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::new(sprite_a_id)),
            );
        });
        let mut interaction = 99_u8;
        assert_eq!(
            acacia_sprite_renderer_get_mask_interaction(ffi_entity, Out::from(&mut interaction)),
            StatusCode::Ok
        );
        assert_eq!(interaction, 0);
        assert_eq!(
            acacia_sprite_renderer_set_mask_interaction(ffi_entity, 1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_get_mask_interaction(ffi_entity, Out::from(&mut interaction)),
            StatusCode::Ok
        );
        assert_eq!(interaction, 1);
        assert_eq!(
            acacia_sprite_renderer_set_mask_interaction(ffi_entity, 3),
            StatusCode::InvalidArgument
        );

        // Clearing sprite handle to nil succeeds.
        assert_eq!(acacia_sprite_mask_set_sprite(ffi_entity, Some(&nil)), StatusCode::Ok);
        assert_eq!(
            acacia_sprite_mask_get_sprite(ffi_entity, Out::from(&mut out_id)),
            StatusCode::Ok
        );
        assert_eq!(out_id, nil);
    });

    // Deferred read-your-writes & flush.
    let e2 = world.spawn();
    world.add_component(e2, SpriteMask::default());
    world.add_component(
        e2,
        acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::new(sprite_a_id)),
    );
    let ffi_e2 = FfiEntity::from(e2);
    enter_world(&mut world, |scope| {
        begin_script_overlay();
        enter_deferred();
        assert_eq!(acacia_sprite_mask_set_sprite(ffi_e2, Some(&sprite_a)), StatusCode::Ok);
        assert_eq!(acacia_sprite_mask_set_alpha_cutoff(ffi_e2, 0.75), StatusCode::Ok);
        assert_eq!(
            acacia_sprite_mask_set_is_custom_range_active(ffi_e2, FfiBool(1)),
            StatusCode::Ok
        );
        assert_eq!(acacia_sprite_mask_set_front_sort_layer(ffi_e2, 3), StatusCode::Ok);
        assert_eq!(acacia_sprite_mask_set_front_sort_order(ffi_e2, 8), StatusCode::Ok);
        assert_eq!(acacia_sprite_mask_set_back_sort_layer(ffi_e2, 1), StatusCode::Ok);
        assert_eq!(acacia_sprite_mask_set_back_sort_order(ffi_e2, -4), StatusCode::Ok);
        assert_eq!(acacia_sprite_renderer_set_mask_interaction(ffi_e2, 2), StatusCode::Ok);
        scope.with_mut(|w| assert_eq!(managed_component_exists(w, e2, 89), Some(true)));

        let mut cutoff = 0.0_f32;
        let mut interaction = 0_u8;
        assert_eq!(
            acacia_sprite_mask_get_alpha_cutoff(ffi_e2, Out::from(&mut cutoff)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_sprite_renderer_get_mask_interaction(ffi_e2, Out::from(&mut interaction)),
            StatusCode::Ok
        );
        assert_eq!(cutoff, 0.75);
        assert_eq!(interaction, 2);

        exit_deferred();
        end_script_overlay();
    });
    assert_eq!(flush_core_commands(&mut world), StatusCode::Ok);
    let mask = world.get_component::<SpriteMask>(e2).expect("flushed SpriteMask");
    assert_eq!(mask.alpha_cutoff(), 0.75);
    assert!(mask.is_custom_range_active());
    assert_eq!(mask.front_sort_layer(), SortLayer::new(3));
    assert_eq!(mask.front_sort_order(), SortOrder::new(8));
    assert_eq!(mask.back_sort_layer(), SortLayer::new(1));
    assert_eq!(mask.back_sort_order(), SortOrder::new(-4));
    let renderer = world
        .get_component::<SpriteRenderer>(e2)
        .expect("flushed SpriteRenderer");
    assert_eq!(renderer.mask_interaction(), SpriteMaskInteraction::VisibleOutsideMask);
}
