use super::*;
use acacia_rendering2d_ffi::sprite_renderer::acacia_sprite_renderer_set_color;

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
                acacia_render2d::engine::sprite_renderer_from_handle(acacia_loader::Handle::new(AssetId::new())),
            );
        });
        let first = Color::new(0.25, 0.5, 0.75, 0.125);
        assert_eq!(acacia_sprite_renderer_set_color(entity, Some(&first)), StatusCode::Ok);
        assert_eq!(color_of(entity), Ok(first));
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<SpriteRenderer>(e).unwrap().color(),
                acacia_core::Color::new(0.25, 0.5, 0.75, 0.125)
            );
        });

        enter_deferred();
        begin_script_overlay();
        let transparent_red = Color::new(1.0, 0.0, 0.0, 0.0);
        assert_eq!(
            acacia_sprite_renderer_set_color(entity, Some(&transparent_red)),
            StatusCode::Ok
        );
        assert_eq!(color_of(entity), Ok(transparent_red));
        scope.with_mut(|world| {
            assert_eq!(world.get_component::<SpriteRenderer>(e).unwrap().color().a(), 0.125);
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<SpriteRenderer>(e).unwrap().color(),
                acacia_core::Color::new(1.0, 0.0, 0.0, 0.0)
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
                // SAFETY: `Color` is four `f32` in order, and every bit pattern is one.
                let color = unsafe { core::mem::transmute::<[f32; 4], Color>(channels) };
                assert_eq!(
                    acacia_sprite_renderer_set_color(entity, Some(&color)),
                    StatusCode::InvalidArgument
                );
                assert_eq!(
                    peek_last_error(),
                    "sprite color channels must be finite and in range 0..1"
                );
            }
        }
        let color = Color::new(1.0, 1.0, 1.0, 1.0);
        assert_eq!(
            acacia_sprite_renderer_set_color(entity, Some(&color)),
            StatusCode::ComponentNotFound
        );
        assert_eq!(color_of(entity), Err(StatusCode::ComponentNotFound));
        assert_eq!(
            acacia_sprite_renderer_set_color(entity, None),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "color: null pointer");
        assert_eq!(
            acacia_sprite_renderer_get_color(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_color: null pointer");
        assert!(take_commands().is_empty());
    })
    .expect("no world is bound");
    reset_dispatch_state();
}
