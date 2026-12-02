use acacia_app::App;

use crate::GizmosPlugin;

#[test]
fn plugin_collects_and_advances_frames() {
    let mut app = App::new();
    app.add_plugin(GizmosPlugin);

    #[cfg(not(feature = "server"))]
    {
        use acacia_core::Color;
        use glam::{Vec2, Vec3};

        use crate::{GizmoConfigStore, GizmoRenderFrame, Gizmos2D, Gizmos3D};

        assert!(app.world.get_resource::<GizmoConfigStore>().is_some());
        assert!(app.world.get_resource::<GizmoRenderFrame>().is_some());
        {
            let g3 = app.world.get_resource_mut::<Gizmos3D>().expect("Gizmos3D");
            g3.line(Vec3::ZERO, Vec3::X, Color::RED);
        }
        {
            let g2 = app.world.get_resource_mut::<Gizmos2D>().expect("Gizmos2D");
            g2.line(Vec2::ZERO, Vec2::Y, Color::GREEN);
        }
        app.schedule.run_once(&mut app.world);

        // PostRender clears both immediate collectors and the frame output buffer at end of tick.
        let g3 = app.world.get_resource::<Gizmos3D>().expect("Gizmos3D");
        let g2 = app.world.get_resource::<Gizmos2D>().expect("Gizmos2D");
        assert_eq!(g3.segment_count(), 0);
        assert_eq!(g2.segment_count(), 0);
        let frame = app.world.get_resource::<GizmoRenderFrame>().expect("GizmoRenderFrame");
        assert!(frame.is_empty());
    }
}

#[cfg(all(not(feature = "server"), feature = "dimension-3d"))]
#[test]
fn plugin_collects_3d_renderer_components() {
    use acacia_core::Color;
    use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
    use acacia_ecs::{Phase, Resource};
    use glam::Vec3;

    use crate::{GizmoAsset3D, GizmoRenderFrame, GizmoRenderer3D};

    #[derive(Default)]
    struct Observed(Option<(usize, f32)>);
    impl Resource for Observed {}

    let mut app = App::new();
    app.add_plugin(GizmosPlugin);
    app.add_resource(Observed::default());
    app.world.register_component::<LocalTransform3D>("LocalTransform3D");
    app.world.register_component::<GlobalTransform3D>("GlobalTransform3D");

    let mut asset = GizmoAsset3D::new();
    asset.line(Vec3::ZERO, Vec3::X, Color::YELLOW);
    let entity = app.world.spawn();
    app.world.add_component(entity, LocalTransform3D::identity());
    app.world.add_component(
        entity,
        GlobalTransform3D {
            position: Vec3::new(2.0, 0.0, 0.0),
            ..GlobalTransform3D::identity()
        },
    );
    app.world.add_component(
        entity,
        GizmoRenderer3D {
            asset,
            ..Default::default()
        },
    );

    app.add_exclusive_system(Phase::Render, |world| {
        let count = world
            .get_resource::<GizmoRenderFrame>()
            .map(|f| (f.batch_3d.segments.len(), f.batch_3d.segments[0].a[0]));
        world.get_resource_mut::<Observed>().unwrap().0 = count;
    });

    app.schedule.run_once(&mut app.world);
    let observed = app.world.get_resource::<Observed>().unwrap().0.expect("observed");
    assert_eq!(observed.0, 1);
    assert!((observed.1 - 2.0).abs() < 1e-5);
}

#[test]
fn plugin_install_is_idempotent() {
    let mut app = App::new();
    app.add_plugin(GizmosPlugin);
    app.add_plugin(GizmosPlugin);

    #[cfg(not(feature = "server"))]
    {
        use acacia_core::Color;
        use acacia_ecs::{Phase, Resource};
        use glam::Vec3;

        use crate::{GizmoRenderFrame, Gizmos3D};

        #[derive(Default)]
        struct SegmentCount(Option<usize>);
        impl Resource for SegmentCount {}

        app.add_resource(SegmentCount::default());
        app.world
            .get_resource_mut::<Gizmos3D>()
            .expect("Gizmos3D")
            .line(Vec3::ZERO, Vec3::X, Color::WHITE);
        app.add_exclusive_system(Phase::Render, |world| {
            let count = world
                .get_resource::<GizmoRenderFrame>()
                .map(|f| f.batch_3d.segments.len());
            world.get_resource_mut::<SegmentCount>().unwrap().0 = count;
        });

        app.schedule.run_once(&mut app.world);
        assert_eq!(app.world.get_resource::<SegmentCount>().unwrap().0, Some(1));
    }
}
