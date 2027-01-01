use acacia_app::App;
use acacia_core::Vector3;
use acacia_ecs::{Phase, Transform3D, World, WorldTransform3D};
use acacia_tween::target::TransformProperty;
use acacia_tween::{TweenClip, TweenPreview, TweenTarget};
use acacia_tweening_editor::tween_preview::bindings::resolve_bindings;
use acacia_tweening_editor::tween_preview::frame::TweenFramePreview;
use acacia_tweening_editor::tween_preview::{TweenPreviewBinding, TweenPreviewTarget};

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
    app.world.register_component::<Transform3D>("Transform3D");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    let node = app.world.spawn();
    let initial = Vector3::new(1., 2., 3.);
    app.world
        .add_component(node, Transform3D::identity().with_local_position(initial));
    app.world.add_component(node, WorldTransform3D::default());
    app.update();

    let clip = TweenClip::to(
        TweenTarget::<Vector3>::named("position").unwrap(),
        Vector3::new(5., 6., 7.),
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
                .get_component::<Transform3D>(node)
                .unwrap()
                .local_position(),
            Vector3::new(3., 4., 5.)
        );
    }
    assert_eq!(
        app.world.get_component::<Transform3D>(node).unwrap().local_position(),
        initial
    );

    let rendered = std::sync::Arc::new(std::sync::Mutex::new(Vector3::ZERO));
    let observed = rendered.clone();
    app.add_exclusive_system(Phase::Render, move |world: &mut World| {
        *observed.lock().unwrap() = world.get_component::<WorldTransform3D>(node).unwrap().position();
    });
    let frame = TweenFramePreview::new(&mut app.world, clip, bindings, 0.5).unwrap();
    frame.render(&mut app).unwrap();
    assert_eq!(*rendered.lock().unwrap(), Vector3::new(3., 4., 5.));
    assert_eq!(
        app.world.get_component::<Transform3D>(node).unwrap().local_position(),
        initial
    );
    assert!(resolve_bindings(&app.world, &descriptions, |_| None).is_err());
}
