use super::*;
use acacia_core::Entity;
use acacia_ecs::{GlobalTransform3D, LocalTransform3D, Phase, Resource};
use acacia_tween::{TweenPlugin, TweenTarget};
use glam::Vec3;

#[derive(Default)]
struct Observations {
    updates: Vec<Vec3>,
    renders: Vec<Vec3>,
    ends: usize,
}
impl Resource for Observations {}

fn fixture() -> (App, Entity, TweenFramePreview) {
    let mut app = App::new();
    app.world
        .register_component::<LocalTransform3D>("LocalTransform3D");
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    let entity = app.world.spawn();
    app.world.add_component(entity, LocalTransform3D::default());
    app.world
        .add_component(entity, GlobalTransform3D::default());
    app.world.insert_resource(Observations::default());
    app.add_exclusive_system(Phase::Update, move |world: &mut World| {
        let value = world
            .get_component::<LocalTransform3D>(entity)
            .map(|t| t.position);
        if let Some(value) = value {
            world.resource_mut::<Observations>().updates.push(value);
        }
    });
    app.add_exclusive_system(Phase::PreRender, |world: &mut World| {
        world.propagate_transforms_3d();
    });
    app.add_exclusive_system(Phase::Render, move |world: &mut World| {
        let value = world
            .get_component::<GlobalTransform3D>(entity)
            .map(|t| t.position);
        if let Some(value) = value {
            world.resource_mut::<Observations>().renders.push(value);
        }
    });
    app.add_exclusive_system(Phase::PostRender, |world: &mut World| {
        world.resource_mut::<Observations>().ends += 1;
    });
    let clip = TweenClip::to(
        TweenTarget::<Vec3>::named("position").unwrap(),
        Vec3::new(10., 0., 0.),
        1.,
        Default::default(),
    )
    .unwrap()
    .append(TweenClip::named_callback("must not run").unwrap())
    .unwrap()
    .append(
        TweenClip::to(
            TweenTarget::<Vec3>::named("position").unwrap(),
            Vec3::ZERO,
            1.,
            Default::default(),
        )
        .unwrap(),
    )
    .unwrap();
    let mut bindings = TweenBindings::new();
    bindings
        .bind_target("position", TweenTarget::local_position_3d(entity).unwrap())
        .unwrap();
    let preview = TweenFramePreview::new(&mut app.world, clip, bindings, 1.5).unwrap();
    (app, entity, preview)
}

#[test]
fn native_sample_is_visible_during_render_and_restored_before_next_update() {
    let (mut app, entity, preview) = fixture();
    for _ in 0..3 {
        preview.render(&mut app).unwrap();
        assert_eq!(
            app.world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position,
            Vec3::ZERO
        );
        assert_eq!(
            app.world
                .get_component::<GlobalTransform3D>(entity)
                .unwrap()
                .position,
            Vec3::ZERO
        );
    }
    assert_eq!(
        app.world.resource::<Observations>().updates,
        [Vec3::ZERO; 3]
    );
    assert_eq!(
        app.world.resource::<Observations>().renders,
        [Vec3::new(5., 0., 0.); 3]
    );
    assert_eq!(app.world.resource::<Observations>().ends, 3);
    let report = TweenPlugin::drain_callbacks(&mut app.world);
    assert_eq!(report.invoked, 0);
    app.update();
    assert_eq!(
        *app.world.resource::<Observations>().renders.last().unwrap(),
        Vec3::ZERO
    );
}

#[test]
fn render_panic_restores_original_values_before_reporting_failure() {
    let (mut app, entity, preview) = fixture();
    app.add_exclusive_system(Phase::Render, |_: &mut World| panic!("render failed"));
    let error = preview.render(&mut app).unwrap_err();
    assert!(
        matches!(error, TweenFrameError::Engine(TickPanic { message }) if message == "render failed")
    );
    assert_eq!(
        app.world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position,
        Vec3::ZERO
    );
}

#[test]
fn missing_target_finishes_frame_and_reports_preview_error() {
    let (mut app, entity, preview) = fixture();
    app.world.despawn(entity);
    assert!(matches!(
        preview.render(&mut app),
        Err(TweenFrameError::Preview(_))
    ));
    assert_eq!(app.world.resource::<Observations>().ends, 1);
}

#[test]
fn invalid_new_sample_does_not_change_world() {
    let (mut app, entity, preview) = fixture();
    assert!(
        TweenFramePreview::new(&mut app.world, preview.clip, preview.bindings, f64::NAN).is_err()
    );
    assert_eq!(
        app.world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position,
        Vec3::ZERO
    );
}
