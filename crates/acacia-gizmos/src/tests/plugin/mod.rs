use acacia_app::App;
#[cfg(not(feature = "server"))]
use acacia_core::{Vector2, Vector3};

use crate::GizmosPlugin;

#[test]
fn plugin_collects_and_advances_frames() {
    let mut app = App::new();
    app.add_plugin(GizmosPlugin);

    #[cfg(not(feature = "server"))]
    {
        use acacia_core::Color;

        use crate::{GizmoConfig, GizmoRenderFrame, Gizmos2D, Gizmos3D};

        assert!(app.world.get_resource::<GizmoConfig>().is_some());
        assert!(app.world.get_resource::<GizmoRenderFrame>().is_some());
        {
            let mut g3 = app.world.get_resource_mut::<Gizmos3D>().expect("Gizmos3D");
            g3.line(Vector3::ZERO, Vector3::UNIT_X, Color::RED);
        }
        {
            let mut g2 = app.world.get_resource_mut::<Gizmos2D>().expect("Gizmos2D");
            g2.line(Vector2::ZERO, Vector2::UNIT_Y, Color::GREEN);
        }
        app.schedule.run_once(&mut app.world);

        // PostRender clears both immediate collectors and the frame output buffer at end of tick.
        let g3 = app.world.get_resource::<Gizmos3D>().expect("Gizmos3D");
        let g2 = app.world.get_resource::<Gizmos2D>().expect("Gizmos2D");
        assert_eq!(g3.recorder.total_segments(), 0);
        assert_eq!(g2.recorder.total_segments(), 0);
        let frame = app.world.get_resource::<GizmoRenderFrame>().expect("GizmoRenderFrame");
        assert!(frame.is_empty());
    }
}

#[cfg(all(not(feature = "server"), feature = "dimension-3d"))]
#[test]
fn plugin_collects_3d_renderer_components() {
    use acacia_core::Color;
    use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
    use acacia_ecs::{Phase, Resource};

    use crate::{GizmoRenderFrame, GizmoRenderer3D, RetainedGizmo3D};

    #[derive(Default)]
    struct Observed(Option<(usize, f32)>);
    impl Resource for Observed {}

    let mut app = App::new();
    app.add_plugin(GizmosPlugin);
    app.add_resource(Observed::default());
    app.world.register_component::<Transform3D>("Transform3D");
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");

    let mut gizmo = RetainedGizmo3D::new();
    gizmo.line(Vector3::ZERO, Vector3::UNIT_X, Color::YELLOW);
    let entity = app.world.spawn();
    app.world.add_component(entity, Transform3D::identity());
    app.world.add_component(
        entity,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vector3::new(2.0, 0.0, 0.0))
            .to_world(),
    );
    app.world.add_component(
        entity,
        GizmoRenderer3D {
            gizmo,
            ..Default::default()
        },
    );

    app.add_exclusive_system(Phase::Render, |world| {
        let count = world.get_resource::<GizmoRenderFrame>().map(|f| {
            (
                f.batch_3d.segments.len(),
                f.batch_3d.segments.first().map_or(0.0, |s| s.a[0]),
            )
        });
        world.get_resource_mut::<Observed>().unwrap().0 = count;
    });

    app.schedule.run_once(&mut app.world);
    let observed = app.world.get_resource::<Observed>().unwrap().0.expect("observed");
    assert_eq!(observed.0, 1);
    assert!((observed.1 - 2.0).abs() < 1e-5);

    assert!(app.world.set_component_enabled::<GizmoRenderer3D>(entity, false));
    app.world.resource_mut::<Observed>().0 = None;
    app.schedule.run_once(&mut app.world);
    let drawn = app.world.get_resource::<Observed>().unwrap().0;
    assert_eq!(drawn, Some((0, 0.0)), "a disabled renderer draws nothing");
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

        use crate::{GizmoRenderFrame, Gizmos3D};

        #[derive(Default)]
        struct SegmentCount(Option<usize>);
        impl Resource for SegmentCount {}

        app.add_resource(SegmentCount::default());
        app.world
            .get_resource_mut::<Gizmos3D>()
            .expect("Gizmos3D")
            .line(Vector3::ZERO, Vector3::UNIT_X, Color::WHITE);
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

#[cfg(not(feature = "server"))]
#[test]
fn development_and_editor_builds_draw_gizmos() {
    // Tests build with `debug_assertions`, the development configuration.
    assert!(crate::Gizmos3D::new().recorder.draws);
    assert!(crate::Gizmos2D::new().recorder.draws);
}

#[cfg(not(feature = "server"))]
#[test]
fn a_release_configuration_draws_nothing() {
    use acacia_core::Color;
    use acacia_ecs::{Phase, Resource};

    use crate::{GizmoConfig, GizmoRenderFrame, Gizmos2D, Gizmos3D};

    #[derive(Default)]
    struct Observed(Option<bool>);
    impl Resource for Observed {}

    let mut app = App::new();
    crate::plugin::install(&mut app, false);
    app.add_resource(Observed::default());

    assert!(
        app.world
            .get_resource::<GizmoConfig>()
            .expect("GizmoConfig")
            .is_enabled()
    );
    {
        let mut g3 = app.world.get_resource_mut::<Gizmos3D>().expect("Gizmos3D");
        g3.line(Vector3::ZERO, Vector3::UNIT_X, Color::RED);
        g3.with_duration(5.0).wire_sphere(Vector3::ZERO, 1.0, Color::WHITE);
        assert!(g3.recorder.is_empty(), "a release build records no 3D call");
    }
    {
        let mut g2 = app.world.get_resource_mut::<Gizmos2D>().expect("Gizmos2D");
        g2.circle(Vector2::ZERO, 2.0, Color::GREEN);
        assert!(g2.recorder.is_empty(), "a release build records no 2D call");
    }
    #[cfg(feature = "dimension-3d")]
    {
        use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};

        use crate::{GizmoRenderer3D, RetainedGizmo3D};

        app.world.register_component::<Transform3D>("Transform3D");
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        let mut gizmo = RetainedGizmo3D::new();
        gizmo.line(Vector3::ZERO, Vector3::UNIT_X, Color::YELLOW);
        let entity = app.world.spawn();
        app.world.add_component(entity, Transform3D::identity());
        app.world.add_component(entity, Transform3D::identity().to_world());
        app.world.add_component(
            entity,
            GizmoRenderer3D {
                gizmo,
                ..Default::default()
            },
        );
    }
    app.add_exclusive_system(Phase::Render, |world| {
        let empty = world.get_resource::<GizmoRenderFrame>().map(|frame| frame.is_empty());
        world.get_resource_mut::<Observed>().unwrap().0 = empty;
    });

    app.schedule.run_once(&mut app.world);
    let observed = app.world.get_resource::<Observed>().unwrap().0;
    assert_eq!(
        observed,
        Some(true),
        "a release build collects no gizmo, retained ones included"
    );
}

#[cfg(not(feature = "server"))]
#[test]
fn a_release_configuration_collects_nothing_the_resources_hold() {
    use acacia_core::Color;
    use acacia_ecs::{Phase, Resource};

    use crate::{GizmoRenderFrame, Gizmos3D};

    #[derive(Default)]
    struct Observed(Option<bool>);
    impl Resource for Observed {}

    // The C ABI can insert the gizmo resources before the plugin runs; the
    // plugin keeps them, and collection still leaves the frame empty.
    let mut app = App::new();
    let mut early = Gizmos3D::new();
    early.line(Vector3::ZERO, Vector3::UNIT_X, Color::RED);
    app.add_resource(early);
    crate::plugin::install(&mut app, false);
    app.add_resource(Observed::default());
    app.add_exclusive_system(Phase::Render, |world| {
        let empty = world.get_resource::<GizmoRenderFrame>().map(|frame| frame.is_empty());
        world.get_resource_mut::<Observed>().unwrap().0 = empty;
    });

    app.schedule.run_once(&mut app.world);
    assert_eq!(app.world.get_resource::<Observed>().unwrap().0, Some(true));
}

#[test]
fn every_build_registers_the_renderers_and_describes_them_once() {
    use acacia_node::NodeComponentRegistry;

    use crate::{GizmoRenderer2D, GizmoRenderer3D};

    let mut app = App::new();
    app.add_resource(NodeComponentRegistry::new());
    app.add_plugin(GizmosPlugin);
    app.add_plugin(GizmosPlugin);
    for renderer in [
        acacia_core::ComponentTypeId::of::<GizmoRenderer2D>(),
        acacia_core::ComponentTypeId::of::<GizmoRenderer3D>(),
    ] {
        assert!(app.world.component_is_enableable(renderer));
    }
    let registry = app.world.resource::<NodeComponentRegistry>();
    for name in ["GizmoRenderer2D", "GizmoRenderer3D"] {
        assert_eq!(
            registry
                .descriptors()
                .filter(|descriptor| descriptor.name == name)
                .count(),
            1,
            "{name}"
        );
    }
}
