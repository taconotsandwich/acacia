#![cfg(all(feature = "ui", feature = "test-fixtures"))]
#[path = "../../acacia-script-cs/src/test_fixtures/tween/ui_images.rs"]
mod images;
#[path = "../../acacia-script-cs/src/test_fixtures/tween/ui_scene.rs"]
mod scene;
use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_tween::{
    TweenClip, TweenClock, TweenPlugin, TweenPreview, TweenTarget, TweenUpdatePhase, runtime,
};
use acacia_ui_api::UiElementId;
use acacia_ui_mount::UiDocumentStore;
use acacia_ui_style::{BackgroundPositionAxis as Axis, CssProperty, LengthPercentage as Length};
use glam::Vec2;

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

fn target(canvas: Entity, element: UiElementId, name: &str) -> TweenTarget<Vec2> {
    TweenTarget::ui_vector2(canvas, element, acacia_ui_style::longhand_id(name).unwrap()).unwrap()
}
fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
}
fn value(world: &World, canvas: Entity, element: UiElementId, background: bool) -> Vec2 {
    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let state = store.get(canvas).unwrap();
    let style = state.style(state.resolve(element).unwrap());
    let position = if background {
        style.background_position
    } else {
        style.object_position
    };
    let px = |axis| match axis {
        Axis::Offset(Length::Px(v)) => v,
        _ => panic!("expected pixels: {axis:?}"),
    };
    Vec2::new(px(position.x), px(position.y))
}
fn image(world: &World, canvas: Entity) -> UiElementId {
    world
        .get_resource::<UiDocumentStore>()
        .unwrap()
        .get(canvas)
        .unwrap()
        .element_handle("image")
        .unwrap()
}

#[test]
fn image_percentages_and_edge_offsets_capture_painted_geometry() {
    let mut world = World::new();
    let (canvas, first, _) = scene::install(&mut world);
    images::image_metrics(&mut world, [80., 20.]);
    let image = image(&world, canvas);
    let object = TweenClip::to(
        target(canvas, image, "object-position"),
        Vec2::new(20., 20.),
        1.,
        Default::default(),
    )
    .unwrap();
    let background = TweenClip::to(
        target(canvas, first, "background-position"),
        Vec2::ZERO,
        1.,
        Default::default(),
    )
    .unwrap();
    let handle = object.join(background).unwrap().play(&mut world).unwrap();
    // Image: contain fits 80x20 to 100x25 in a 100x60 quad, centered at (0,17.5).
    // Background: 40x10 in 100x40, right 10% and bottom 5px -> (50,25).
    tick(&mut world, 0.5);
    assert_eq!(value(&world, canvas, image, false), Vec2::new(10., 18.75));
    assert_eq!(value(&world, canvas, first, true), Vec2::new(25., 12.5));
    tick(&mut world, 0.5);
    assert!(!handle.is_active(&world));
}

#[test]
fn delayed_image_capture_observes_latest_frame_and_preview_restores_units() {
    let mut world = World::new();
    let (canvas, _, _) = scene::install(&mut world);
    images::image_metrics(&mut world, [80., 20.]);
    let image = image(&world, canvas);
    let clip = TweenClip::delay(1.)
        .unwrap()
        .append(
            TweenClip::to(
                target(canvas, image, "object-position"),
                Vec2::new(40., 20.),
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap();
    let handle = clip.play(&mut world).unwrap();
    tick(&mut world, 0.5);
    images::image_metrics(&mut world, [120., 120.]);
    tick(&mut world, 1.);
    assert_eq!(value(&world, canvas, image, false), Vec2::new(30., 10.));
    handle.kill(&mut world).unwrap();
    let store = world.get_resource_mut::<UiDocumentStore>().unwrap();
    let state = store.get_mut(canvas).unwrap();
    state
        .clear_style(
            image,
            acacia_ui_style::longhand_id("object-position").unwrap(),
        )
        .unwrap();
    scene::settle(&mut world);
    let mut preview = TweenPreview::begin(&mut world, &clip, &Default::default()).unwrap();
    preview.seek(1.5).unwrap();
    assert_eq!(
        value(preview.world(), canvas, image, false),
        Vec2::new(30., 10.)
    );
    preview.restore().unwrap();
    drop(preview);
    let store = world.get_resource::<UiDocumentStore>().unwrap();
    let saved = store
        .get(canvas)
        .unwrap()
        .capture_style(
            image,
            acacia_ui_style::longhand_id("object-position").unwrap(),
        )
        .unwrap();
    assert!(saved.presentation().is_none());
    assert!(
        matches!(saved.computed(), CssProperty::ObjectPosition(p) if p.x == Axis::Offset(Length::Percent(50.)))
    );
}

#[test]
fn image_capture_and_sampling_allocate_nothing_after_admission() {
    let mut world = World::new();
    let (canvas, first, _) = scene::install(&mut world);
    images::image_metrics(&mut world, [80., 20.]);
    let image = image(&world, canvas);
    let handle = TweenClip::to(
        target(canvas, image, "object-position"),
        Vec2::new(20., 20.),
        1.,
        Default::default(),
    )
    .unwrap()
    .join(
        TweenClip::to(
            target(canvas, first, "background-position"),
            Vec2::ZERO,
            1.,
            Default::default(),
        )
        .unwrap(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    let (_, stats) = allocations_during(|| {
        for _ in 0..128 {
            tick(&mut world, 1. / 128.);
        }
    });
    assert_eq!(stats, 0, "{stats:?}");
    assert!(!handle.is_active(&world));
}
