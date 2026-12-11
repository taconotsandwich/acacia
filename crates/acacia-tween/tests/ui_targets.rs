#![cfg(all(feature = "ui", feature = "test-fixtures"))]
#[path = "ui_targets/css_motion/mod.rs"]
mod css_motion;
#[path = "support/outcomes.rs"]
mod outcomes;
use outcomes::reported_outcome;
#[path = "../../acacia-ui-ffi/src/tween_test_fixtures/scene.rs"]
mod scene;
use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_tween::{
    TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenPreview, TweenSettings, TweenTarget,
    TweenUpdatePhase, runtime,
};
use acacia_ui_api::{UiElementId, UiPropertyId};
use acacia_ui_mount::{UICanvas, UiDocumentStore};
use acacia_ui_style::{CssProperty, LengthPercentageAuto as Auto};
use glam::{Vec2, Vec4};
#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

fn property(name: &str) -> UiPropertyId {
    acacia_ui_style::longhand_id(name).unwrap()
}
fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
}
fn clip(canvas: Entity, element: UiElementId, name: &str, end: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::ui_float(canvas, element, property(name)).unwrap(),
        end,
        1.,
        Default::default(),
    )
    .unwrap()
}
fn read(world: &World, canvas: Entity, element: UiElementId, name: &str) -> CssProperty {
    world
        .get_resource::<UiDocumentStore>()
        .unwrap()
        .get(canvas)
        .unwrap()
        .capture_style(element, property(name))
        .unwrap()
        .computed()
        .clone()
}
#[test]
fn ui_sequence_controls_real_values_captures_late_and_conserves_large_delta() {
    for small in [false, true] {
        let mut world = World::new();
        let (canvas, first, second) = scene::install(&mut world);
        let sequence = clip(canvas, first, "width", 200.)
            .append(TweenClip::delay(0.5).unwrap())
            .unwrap()
            .append(clip(canvas, second, "width", 300.))
            .unwrap()
            .append(clip(canvas, second, "width", 100.))
            .unwrap();
        let handle = sequence.play(&mut world).unwrap();
        tick(&mut world, 0.5);
        assert_eq!(read(&world, canvas, first, "width"), CssProperty::Width(Auto::Px(150.)));
        assert_eq!(
            read(&world, canvas, second, "width"),
            CssProperty::Width(Auto::Percent(50.))
        );
        tick(&mut world, 0.75);
        assert_eq!(
            read(&world, canvas, second, "width"),
            CssProperty::Width(Auto::Percent(50.))
        );
        if small {
            for _ in 0..7 {
                tick(&mut world, 0.25);
            }
        } else {
            tick(&mut world, 1.75);
        }
        assert_eq!(
            read(&world, canvas, second, "width"),
            CssProperty::Width(Auto::Px(200.))
        );
        tick(&mut world, 0.5);
        assert!(!handle.is_active(&world));
        scene::settle(&mut world);
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(canvas).unwrap();
        assert_eq!(state.layout_rect(state.resolve(second).unwrap()).unwrap().width, 100.);
    }
}
#[test]
fn vector_angle_and_linear_color_reach_actual_computed_styles() {
    let mut world = World::new();
    let (canvas, first, second) = scene::install(&mut world);
    let vector = TweenClip::to(
        TweenTarget::ui_vector2(canvas, second, property("translate")).unwrap(),
        Vec2::new(150., 60.),
        1.,
        Default::default(),
    )
    .unwrap();
    let scale = TweenClip::to(
        TweenTarget::ui_vector2(canvas, first, property("scale")).unwrap(),
        Vec2::new(3., 5.),
        1.,
        Default::default(),
    )
    .unwrap();
    let color = TweenClip::to(
        TweenTarget::ui_color(canvas, first, property("background-color")).unwrap(),
        Vec4::ZERO,
        1.,
        Default::default(),
    )
    .unwrap();
    vector
        .join(scale)
        .unwrap()
        .join(color)
        .unwrap()
        .join(clip(canvas, first, "rotate", std::f32::consts::PI))
        .unwrap()
        .play(&mut world)
        .unwrap();
    tick(&mut world, 0.5);
    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let state = store.get(canvas).unwrap();
    let a = state.style(state.resolve(first).unwrap());
    let b = state.style(state.resolve(second).unwrap());
    assert_eq!(b.translate.x, acacia_ui_style::LengthPercentage::Px(100.));
    assert_eq!(b.translate.y, acacia_ui_style::LengthPercentage::Px(40.));
    assert_eq!((a.scale.x, a.scale.y), (2., 3.));
    assert!((a.rotate.radians() - std::f32::consts::FRAC_PI_2).abs() < 0.00001);
    let c = a.background_color;
    let rendered = acacia_ui_paint::srgb_to_linear([c.r, c.g, c.b, c.a]);
    assert!(rendered.iter().all(|v| (*v - 0.5).abs() < 0.00001));
}
#[test]
fn ui_preview_restores_percentage_and_exact_override_presence() {
    for overridden in [false, true] {
        let mut world = World::new();
        let (canvas, _, second) = scene::install(&mut world);
        if overridden {
            world
                .get_resource_mut::<UiDocumentStore>()
                .unwrap()
                .get_mut(canvas)
                .unwrap()
                .write_style_now(
                    second,
                    property("width"),
                    &acacia_ui_api::UiPropertyValue::new(acacia_ui_api::UiPropertyValueData::LengthPercentage(
                        acacia_ui_api::UiLengthPercentage::px(123.),
                    )),
                )
                .unwrap();
        }
        let before = read(&world, canvas, second, "width");
        let mut preview =
            TweenPreview::begin(&mut world, &clip(canvas, second, "width", 300.), &Default::default()).unwrap();
        preview.seek(0.5).unwrap();
        preview.seek(0.25).unwrap();
        preview.restore().unwrap();
        drop(preview);
        assert_eq!(read(&world, canvas, second, "width"), before);
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        assert_eq!(
            store
                .get(canvas)
                .unwrap()
                .capture_style(second, property("width"))
                .unwrap()
                .presentation()
                .is_some(),
            overridden
        );
    }
}
#[test]
fn ui_invalidations_reap_active_paused_delayed_and_forced_completion() {
    for mode in 0..3 {
        for change in 0..4 {
            for complete in [false, true] {
                let mut world = World::new();
                let (canvas, first, _) = scene::install(&mut world);
                let clip = clip(canvas, first, "opacity", 0.)
                    .with(TweenSettings {
                        delay: if mode == 2 { 100. } else { 0. },
                        ..Default::default()
                    })
                    .unwrap();
                let handle = clip.play(&mut world).unwrap();
                if mode == 1 {
                    handle.pause(&mut world).unwrap();
                }
                match change {
                    0 => {
                        world.despawn(canvas);
                    }
                    1 => {
                        world.remove_component::<UICanvas>(canvas);
                    }
                    2 => {
                        world.get_resource_mut::<UiDocumentStore>().unwrap().remove(canvas);
                    }
                    _ => {
                        let document = scene::document(true);
                        acacia_ui_mount::systems::canvas_sync::replace_canvas_state_document(
                            world
                                .get_resource_mut::<UiDocumentStore>()
                                .unwrap()
                                .get_mut(canvas)
                                .unwrap(),
                            &document,
                        );
                    }
                }
                if complete {
                    handle.complete(&mut world).unwrap();
                } else {
                    tick(&mut world, 0.1);
                }
                assert!(!handle.is_active(&world));
                let expected = if change == 1 {
                    TweenOutcome::BindingInvalidated
                } else {
                    TweenOutcome::TargetDestroyed
                };
                assert_eq!(reported_outcome(&mut world, &handle), expected);
            }
        }
    }
}
#[test]
fn ui_type_and_domain_errors_are_native_and_scalar_scale_conflicts_with_vector_scale() {
    let mut world = World::new();
    let (canvas, first, _) = scene::install(&mut world);
    assert_eq!(
        clip(canvas, first, "background-color", 0.)
            .play(&mut world)
            .unwrap_err(),
        TweenError::TypeMismatch
    );
    assert_eq!(
        clip(canvas, first, "opacity", -1.).play(&mut world).unwrap_err(),
        TweenError::InvalidValue
    );
    assert_eq!(
        clip(canvas, first, "width", -1.).play(&mut world).unwrap_err(),
        TweenError::InvalidValue
    );
    let uniform = clip(canvas, first, "scale", 2.).play(&mut world).unwrap();
    tick(&mut world, 0.25);
    let vector = TweenClip::to(
        TweenTarget::ui_vector2(canvas, first, property("scale")).unwrap(),
        Vec2::new(3., 5.),
        1.,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 0.25);
    assert_eq!(reported_outcome(&mut world, &uniform), TweenOutcome::Replaced);
    assert!(vector.is_active(&world));
}
#[test]
fn prepared_ui_tween_writes_and_retirement_allocate_nothing() {
    let mut world = World::new();
    let (canvas, first, second) = scene::install(&mut world);
    TweenPlugin::initialize(&mut world, 32).unwrap();
    let root = clip(canvas, first, "width", 200.)
        .join(clip(canvas, second, "opacity", 0.))
        .unwrap()
        .join(
            TweenClip::to(
                TweenTarget::ui_vector2(canvas, first, property("translate")).unwrap(),
                Vec2::ONE,
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap()
        .join(
            TweenClip::to(
                TweenTarget::ui_color(canvas, second, property("background-color")).unwrap(),
                Vec4::ONE,
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
    let (_, count) = allocations_during(|| {
        for _ in 0..128 {
            tick(&mut world, 1. / 128.);
        }
    });
    assert_eq!(count, 0);
    assert!(!root.is_active(&world));
}

#[test]
fn ui_axis_preview_restores_the_original_longhand_and_axes_share_property_ownership() {
    use acacia_tween::TweenAxis;
    let mut world = World::new();
    let (canvas, _, second) = scene::install(&mut world);
    let target = TweenTarget::ui_vector2(canvas, second, property("translate")).unwrap();
    let before = read(&world, canvas, second, "translate");
    let x = TweenClip::to(
        TweenTarget::axis(target.clone(), TweenAxis::X).unwrap(),
        100.,
        1.,
        Default::default(),
    )
    .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &x, &Default::default()).unwrap();
        preview.seek(0.5).unwrap();
    }
    assert_eq!(read(&world, canvas, second, "translate"), before);
    assert!(
        world
            .get_resource::<UiDocumentStore>()
            .unwrap()
            .get(canvas)
            .unwrap()
            .capture_style(second, property("translate"))
            .unwrap()
            .presentation()
            .is_none()
    );
    let a = x.play(&mut world).unwrap();
    tick(&mut world, 0.25);
    let b = TweenClip::to(
        TweenTarget::axis(target, TweenAxis::Y).unwrap(),
        100.,
        1.,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 0.25);
    assert_eq!(reported_outcome(&mut world, &a), TweenOutcome::Replaced);
    assert!(b.is_active(&world));
}

#[test]
fn ui_percentage_capture_uses_the_box_before_rotation_and_scale() {
    let mut world = World::new();
    let (canvas, _, _) = scene::install(&mut world);
    let markup = scene::MARKUP.replace(
        "translate: 25% 50%; transform-origin: 50% 50%;",
        "translate: 25% 50%; transform-origin: 50% 50%; scale: 2 3; rotate: 90deg;",
    );
    let document = acacia_ui_mount::test_support::compile(&markup);
    let second = {
        let state = world
            .get_resource_mut::<UiDocumentStore>()
            .unwrap()
            .get_mut(canvas)
            .unwrap();
        acacia_ui_mount::systems::canvas_sync::replace_canvas_state_document(state, &document);
        state.element_handle("second").unwrap()
    };
    scene::settle(&mut world);
    let clip = TweenClip::to(
        TweenTarget::ui_vector2(canvas, second, property("translate")).unwrap(),
        Vec2::new(150., 60.),
        1.,
        Default::default(),
    )
    .unwrap();
    clip.play(&mut world).unwrap();
    tick(&mut world, 0.5);
    assert_eq!(
        read(&world, canvas, second, "translate"),
        CssProperty::Translate(acacia_ui_style::transform::Translate {
            x: acacia_ui_style::LengthPercentage::Px(100.),
            y: acacia_ui_style::LengthPercentage::Px(40.),
        })
    );
}

#[test]
fn explicit_start_overrides_a_css_keyword_and_later_children_capture_only_on_activation() {
    let mut world = World::new();
    let (canvas, first, _) = scene::install(&mut world);
    let target = TweenTarget::ui_float(canvas, first, property("max-width")).unwrap();
    assert_eq!(
        read(&world, canvas, first, "max-width"),
        CssProperty::MaxWidth(Auto::None)
    );
    let sequence = TweenClip::from_to(target.clone(), 20., 40., 1., Default::default())
        .unwrap()
        .append(TweenClip::to(target, 80., 1., Default::default()).unwrap())
        .unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &sequence, &Default::default()).unwrap();
        preview.seek(1.5).unwrap();
        assert_eq!(
            read(preview.world(), canvas, first, "max-width"),
            CssProperty::MaxWidth(Auto::Px(60.))
        );
        preview.seek(0.25).unwrap();
        assert_eq!(
            read(preview.world(), canvas, first, "max-width"),
            CssProperty::MaxWidth(Auto::Px(25.))
        );
    }
    assert_eq!(
        read(&world, canvas, first, "max-width"),
        CssProperty::MaxWidth(Auto::None)
    );
    sequence.play(&mut world).unwrap();
    tick(&mut world, 1.5);
    assert_eq!(
        read(&world, canvas, first, "max-width"),
        CssProperty::MaxWidth(Auto::Px(60.))
    );
}

#[test]
fn overshooting_curves_saturate_css_domains_without_retiring_playback() {
    let mut world = World::new();
    let (canvas, first, _) = scene::install(&mut world);
    let settings = TweenSettings {
        ease: acacia_tween::Ease::out_back(3.).unwrap(),
        ..Default::default()
    };
    let handle = clip(canvas, first, "opacity", 0.)
        .with(settings.clone())
        .unwrap()
        .join(
            TweenClip::to(
                TweenTarget::ui_color(canvas, first, property("background-color")).unwrap(),
                Vec4::ZERO,
                1.,
                settings,
            )
            .unwrap(),
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
    tick(&mut world, 0.75);
    assert!(handle.is_active(&world));
    assert_eq!(read(&world, canvas, first, "opacity"), CssProperty::Opacity(0.));
    assert_eq!(
        read(&world, canvas, first, "background-color"),
        CssProperty::BackgroundColor(acacia_core::Color::CLEAR)
    );
    tick(&mut world, 0.25);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Completed);
    assert_eq!(
        TweenClip::to(
            TweenTarget::ui_color(canvas, first, property("background-color")).unwrap(),
            Vec4::splat(2.),
            1.,
            Default::default()
        )
        .unwrap()
        .play(&mut world)
        .unwrap_err(),
        TweenError::InvalidValue
    );
}

#[test]
fn ui_material_targets_animate_restore_and_make_zero_allocations_during_playback() {
    use acacia_value::Value;
    let mut world = World::new();
    let (canvas, first, second) = scene::install(&mut world);
    let mix = TweenTarget::ui_material_float(canvas, first, "mix").unwrap();
    let uv = TweenTarget::ui_material_vector2(canvas, first, "uv_scale").unwrap();
    let offset = TweenTarget::ui_material_vector3(canvas, first, "offset").unwrap();
    let bounds = TweenTarget::ui_material_vector4(canvas, first, "bounds").unwrap();
    let tint = TweenTarget::ui_material_color(canvas, first, "tint").unwrap();
    let missing_clip = TweenClip::to(
        TweenTarget::ui_material_float(canvas, second, "missing").unwrap(),
        1.,
        1.,
        Default::default(),
    )
    .unwrap();
    assert_eq!(missing_clip.play(&mut world).unwrap_err(), TweenError::MissingBinding);

    let preview_clip = TweenClip::to(mix.clone(), 0.8, 1., Default::default()).unwrap();
    {
        let mut preview = TweenPreview::begin(&mut world, &preview_clip, &Default::default()).unwrap();
        preview.seek(0.5).unwrap();
    }
    {
        let store = world.get_resource::<UiDocumentStore>().unwrap();
        let state = store.get(canvas).unwrap();
        let idx = state.resolve(first).unwrap();
        assert_eq!(
            state.material_property_in_world(idx, &world, "mix"),
            Some(Value::from_f32(0.2))
        );
    }

    let wrong_type = TweenClip::to(
        TweenTarget::ui_material_float(canvas, first, "uv_scale").unwrap(),
        1.,
        1.,
        Default::default(),
    )
    .unwrap();
    assert_eq!(wrong_type.play(&mut world).unwrap_err(), TweenError::TypeMismatch);

    let clip = TweenClip::delay(0.5)
        .unwrap()
        .append(
            TweenClip::to(mix, 0.8, 1., Default::default())
                .unwrap()
                .join(TweenClip::to(uv, Vec2::new(6., 7.), 1., Default::default()).unwrap())
                .unwrap()
                .join(TweenClip::to(offset, glam::Vec3::new(3., 4., 5.), 1., Default::default()).unwrap())
                .unwrap()
                .join(TweenClip::to(bounds, Vec4::new(0.5, 0.6, 0.7, 0.8), 1., Default::default()).unwrap())
                .unwrap()
                .join(TweenClip::to(tint, acacia_core::Color::CLEAR, 1., Default::default()).unwrap())
                .unwrap(),
        )
        .unwrap()
        .play(&mut world)
        .unwrap();

    let (_, allocs) = allocations_during(|| {
        for _ in 0..128 {
            tick(&mut world, 1.5 / 128.);
        }
    });
    assert_eq!(allocs, 0);
    assert!(!clip.is_active(&world));
    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let state = store.get(canvas).unwrap();
    let idx = state.resolve(first).unwrap();
    let Some(Value::Float(final_mix)) = state.material_property_in_world(idx, &world, "mix") else {
        panic!();
    };
    assert!((final_mix - 0.8).abs() < 1e-4);
    assert_eq!(
        state.material_property_in_world(idx, &world, "uv_scale"),
        Some(Value::Vec2(Vec2::new(6., 7.)))
    );
    assert_eq!(
        state.material_property_in_world(idx, &world, "offset"),
        Some(Value::Vec3(glam::Vec3::new(3., 4., 5.)))
    );
    assert_eq!(
        state.material_property_in_world(idx, &world, "bounds"),
        Some(Value::Vec4(Vec4::new(0.5, 0.6, 0.7, 0.8)))
    );
    assert_eq!(
        state.material_property_in_world(idx, &world, "tint"),
        Some(Value::Color(acacia_core::Color::CLEAR))
    );
}
