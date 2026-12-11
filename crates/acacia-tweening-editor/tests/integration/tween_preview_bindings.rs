use acacia_app::App;
use acacia_ecs::{GlobalTransform3D, LocalTransform3D, Phase, World};
use acacia_tween::target::TransformProperty;
use acacia_tween::{TweenClip, TweenPreview, TweenTarget};
use acacia_tweening_editor::tween_preview::bindings::resolve_bindings;
use acacia_tweening_editor::tween_preview::frame::TweenFramePreview;
use acacia_tweening_editor::tween_preview::{TweenPreviewBinding, TweenPreviewTarget};
use glam::Vec3;

fn binding(name: &str, target: TweenPreviewTarget) -> TweenPreviewBinding {
    TweenPreviewBinding {
        name: name.into(),
        node_id: "node".into(),
        target,
    }
}

#[test]
fn transform_bindings_resolve_frame_preview_and_restore_original_values() {
    let mut app = App::new();
    app.world.register_component::<LocalTransform3D>("LocalTransform3D");
    app.world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    let node = app.world.spawn();
    let initial = Vec3::new(1., 2., 3.);
    app.world.add_component(
        node,
        LocalTransform3D {
            position: initial,
            ..Default::default()
        },
    );
    app.world.add_component(node, GlobalTransform3D::default());
    app.update();

    let clip = TweenClip::to(
        TweenTarget::<Vec3>::named("position").unwrap(),
        Vec3::new(5., 6., 7.),
        1.,
        Default::default(),
    )
    .unwrap();
    let descriptions = [binding(
        "position",
        TweenPreviewTarget::Transform(TransformProperty::LocalPosition3D),
    )];
    let bindings = resolve_bindings(&app.world, &descriptions, |_| Some(node)).unwrap();
    {
        let mut preview = TweenPreview::begin(&mut app.world, &clip, &bindings).unwrap();
        preview.seek(0.5).unwrap();
        assert_eq!(
            preview
                .world()
                .get_component::<LocalTransform3D>(node)
                .unwrap()
                .position,
            Vec3::new(3., 4., 5.)
        );
    }
    assert_eq!(
        app.world.get_component::<LocalTransform3D>(node).unwrap().position,
        initial
    );

    let rendered = std::sync::Arc::new(std::sync::Mutex::new(Vec3::ZERO));
    let observed = rendered.clone();
    app.add_exclusive_system(Phase::Render, move |world: &mut World| {
        *observed.lock().unwrap() = world.get_component::<GlobalTransform3D>(node).unwrap().position;
    });
    let frame = TweenFramePreview::new(&mut app.world, clip, bindings, 0.5).unwrap();
    frame.render(&mut app).unwrap();
    assert_eq!(*rendered.lock().unwrap(), Vec3::new(3., 4., 5.));
    assert_eq!(
        app.world.get_component::<LocalTransform3D>(node).unwrap().position,
        initial
    );
    assert!(resolve_bindings(&app.world, &descriptions, |_| None).is_err());
}
