use super::*;
use acacia_render2d::ffi::{
    acacia_render2d_sprite_renderer_add, acacia_render2d_sprite_renderer_get_color,
    acacia_render2d_sprite_renderer_remove, acacia_render2d_sprite_renderer_set_color,
};
use acacia_scripting_core::types::FfiColor;

#[test]
fn runtime_sprites_grow_beyond_authored_pool_and_remove_independently() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let sprite = AssetId::new();
        let mut entities = Vec::new();
        for _ in 0..100 {
            let entity = acacia_entity_create();
            assert_eq!(
                unsafe {
                    acacia_render2d_sprite_renderer_add(entity, sprite.uuid().as_bytes().as_ptr())
                },
                StatusCode::Ok
            );
            assert_eq!(
                unsafe {
                    acacia_render2d_sprite_renderer_add(entity, sprite.uuid().as_bytes().as_ptr())
                },
                StatusCode::AlreadyExists
            );
            entities.push(entity);
        }
        for entity in entities {
            assert_eq!(
                acacia_render2d_sprite_renderer_remove(entity),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_render2d_sprite_renderer_remove(entity),
                StatusCode::ComponentNotFound
            );
            scope.with_mut(|world| {
                assert!(world.is_alive(entity.into()));
                assert!(
                    world
                        .get_component::<SpriteRenderer>(entity.into())
                        .is_none()
                );
            });
        }
    })
    .expect("no world is bound");
}

#[test]
fn deferred_add_write_remove_and_readd_have_immediate_script_visibility() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();
        let entity = acacia_entity_create();
        let e = entity.into();
        let first = AssetId::new();
        let second = AssetId::new();
        assert_eq!(
            unsafe {
                acacia_render2d_sprite_renderer_add(entity, first.uuid().as_bytes().as_ptr())
            },
            StatusCode::Ok
        );
        scope.with_mut(|world| assert!(world.get_component::<SpriteRenderer>(e).is_none()));
        let mut sprite = [0; 16];
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_get_sprite(entity, sprite.as_mut_ptr()) },
            StatusCode::Ok
        );
        assert_eq!(sprite, *first.uuid().as_bytes());
        assert_eq!(
            acacia_render2d_sprite_renderer_set_flip_x(entity, FfiBool::TRUE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_set_flip_y(entity, FfiBool::TRUE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_set_visible(entity, FfiBool::FALSE),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_set_sorting_order(entity, 42),
            StatusCode::Ok
        );
        let color = FfiColor {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 0.25,
        };
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_set_color(entity, &color) },
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_y(entity),
            FfiBool::TRUE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_sorting_order(entity),
            42
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_remove(entity),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_visible(entity),
            FFI_ERROR_BOOL
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_sorting_order(entity),
            FFI_ERROR_I32
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_set_flip_x(entity, FfiBool::FALSE),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            unsafe {
                acacia_render2d_sprite_renderer_set_sprite(
                    entity,
                    second.uuid().as_bytes().as_ptr(),
                )
            },
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            unsafe {
                acacia_render2d_sprite_renderer_add(entity, second.uuid().as_bytes().as_ptr())
            },
            StatusCode::Ok
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_x(entity),
            FfiBool::FALSE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_flip_y(entity),
            FfiBool::FALSE
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_get_visible(entity),
            FfiBool::TRUE
        );
        assert_eq!(acacia_render2d_sprite_renderer_get_sorting_order(entity), 0);
        let mut out = color;
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_get_color(entity, &mut out) },
            StatusCode::Ok
        );
        assert_eq!([out.r, out.g, out.b, out.a], [1.0; 4]);
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_set_color(entity, &color) },
            StatusCode::Ok
        );
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            let renderer = world.get_component::<SpriteRenderer>(e).unwrap();
            assert_eq!(renderer.sprite.id(), second);
            assert_eq!(renderer.color, [1.0, 0.0, 0.0, 0.25]);
            assert!(!renderer.flip_x());
            assert!(!renderer.flip_y());
            assert!(renderer.is_visible());
            assert_eq!(renderer.order_in_layer, 0);
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn creation_rejects_empty_ids_dead_entities_and_missing_world() {
    reset_dispatch_state();
    let mut world = setup_world();
    let (entity, sprite) = enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let empty = [0; 16];
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_add(entity, empty.as_ptr()) },
            StatusCode::InvalidArgument
        );
        let sprite = AssetId::new();
        scope.with_mut(|world| world.despawn(entity.into()));
        assert_eq!(
            unsafe {
                acacia_render2d_sprite_renderer_add(entity, sprite.uuid().as_bytes().as_ptr())
            },
            StatusCode::EntityDead
        );
        assert_eq!(
            acacia_render2d_sprite_renderer_remove(entity),
            StatusCode::EntityDead
        );
        (entity, sprite)
    })
    .expect("no world is bound");
    assert_eq!(
        unsafe { acacia_render2d_sprite_renderer_add(entity, sprite.uuid().as_bytes().as_ptr()) },
        StatusCode::InternalError
    );
}
