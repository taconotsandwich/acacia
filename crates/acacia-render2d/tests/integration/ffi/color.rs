use super::*;
use acacia_render2d::ffi::{
    acacia_render2d_sprite_renderer_get_color, acacia_render2d_sprite_renderer_set_color,
};
use acacia_scripting_core::types::FfiColor;

#[test]
fn tint_and_alpha_round_trip_immediately_and_during_script_dispatch() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            world.add_component(
                e,
                SpriteRenderer::new(acacia_loader::Handle::new(AssetId::new())),
            );
        });
        let first = FfiColor {
            r: 0.25,
            g: 0.5,
            b: 0.75,
            a: 0.125,
        };
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_set_color(entity, &first) },
            StatusCode::Ok
        );
        let mut out = first;
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_get_color(entity, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out, first);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<SpriteRenderer>(e).unwrap().color,
                [0.25, 0.5, 0.75, 0.125]
            );
        });

        enter_deferred();
        begin_script_overlay();
        let transparent_red = FfiColor {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_set_color(entity, &transparent_red) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_get_color(entity, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out, transparent_red);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<SpriteRenderer>(e).unwrap().color[3],
                0.125
            );
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<SpriteRenderer>(e).unwrap().color,
                [1.0, 0.0, 0.0, 0.0]
            );
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn invalid_color_and_missing_renderer_never_enqueue_a_write() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        enter_deferred();
        begin_script_overlay();
        for channel in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
            for index in 0..4 {
                let mut channels = [1.0; 4];
                channels[index] = channel;
                let [r, g, b, a] = channels;
                assert_eq!(
                    unsafe {
                        acacia_render2d_sprite_renderer_set_color(entity, &FfiColor { r, g, b, a })
                    },
                    StatusCode::InvalidArgument
                );
            }
        }
        let mut color = FfiColor {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_set_color(entity, &color) },
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_get_color(entity, &mut color) },
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_set_color(entity, std::ptr::null()) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_render2d_sprite_renderer_get_color(entity, std::ptr::null_mut()) },
            StatusCode::InvalidArgument
        );
        assert!(take_commands().is_empty());
    })
    .expect("no world is bound");
    reset_dispatch_state();
}
