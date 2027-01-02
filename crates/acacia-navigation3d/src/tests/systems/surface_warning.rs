use std::cell::RefCell;
use std::collections::BTreeSet;

use acacia_app::App;
use acacia_ecs::{Children, FixedTimestep, Parent, WorldTransform3D};
use glam::Vec3;

use crate::{NavMeshSource3D, NavMeshSurface3D, NavigationPlugin3D, SourceSurface3D, engine};

thread_local! {
    static LOGGED: RefCell<Vec<(tracing::Level, String)>> = const { RefCell::new(Vec::new()) };
}

struct Logged;

impl tracing::Subscriber for Logged {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        struct Message(String);
        impl tracing::field::Visit for Message {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        LOGGED.with_borrow_mut(|logged| logged.push((*event.metadata().level(), message.0)));
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

fn capture_warnings(run: impl FnOnce()) -> Vec<String> {
    LOGGED.with_borrow_mut(Vec::clear);
    acacia_tracing_test_support::with_subscriber(Logged, run);
    LOGGED
        .with_borrow_mut(std::mem::take)
        .into_iter()
        .filter(|(level, _)| *level == tracing::Level::WARN)
        .map(|(_, message)| message)
        .collect()
}

fn app() -> App {
    let mut app = App::new();
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep {
        max_iterations: 1,
        ..Default::default()
    });
    app.add_plugin(NavigationPlugin3D);
    app.world.register_component::<WorldTransform3D>("WorldTransform3D");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    app
}

fn floor_source() -> NavMeshSource3D {
    NavMeshSource3D {
        surfaces: vec![SourceSurface3D {
            vertices: vec![
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(0.0, 0.0, 4.0),
                Vec3::new(4.0, 0.0, 4.0),
            ],
            indices: vec![0, 1, 2],
            area: None,
        }],
    }
}

#[test]
fn empty_active_surface_warns_once_and_not_every_tick() {
    let mut app = app();
    let surface = app.world.spawn();
    app.world.add_component(surface, NavMeshSurface3D::default());

    let warnings = capture_warnings(|| {
        for _ in 0..10 {
            app.update();
        }
    });
    assert_eq!(
        warnings.len(),
        1,
        "empty active NavMeshSurface3D should warn exactly once across 10 ticks: {warnings:?}"
    );
    assert!(
        warnings[0].contains("NavMeshSurface3D"),
        "warning should mention NavMeshSurface3D: {:?}",
        warnings[0]
    );
}

#[test]
fn pending_provider_suppresses_empty_surface_warning_until_settled() {
    let mut app = app();
    let surface = app.world.spawn();
    app.world.add_component(surface, NavMeshSurface3D::default());
    engine::set_pending_nav_surfaces_3d(&mut app.world, "test_provider", BTreeSet::from([surface]));

    let while_pending = capture_warnings(|| {
        for _ in 0..5 {
            app.update();
        }
    });
    assert!(
        while_pending.is_empty(),
        "pending provider must suppress empty surface warnings: {while_pending:?}"
    );

    // Clear pending while still empty -> warns once.
    engine::set_pending_nav_surfaces_3d(&mut app.world, "test_provider", BTreeSet::new());
    let after_settled = capture_warnings(|| {
        for _ in 0..5 {
            app.update();
        }
    });
    assert_eq!(
        after_settled.len(),
        1,
        "settled empty surface should warn once: {after_settled:?}"
    );
}

#[test]
fn covered_surface_and_collect_children_false_respect_ownership() {
    let mut app = app();
    let surface = app.world.spawn();
    app.world
        .add_component(surface, NavMeshSurface3D::default().with_collect_children(true));
    let child = app.world.spawn();
    app.world.add_component(child, floor_source());
    app.world.set_parent(child, surface);

    let covered = capture_warnings(|| {
        for _ in 0..5 {
            app.update();
        }
    });
    assert!(covered.is_empty(), "covered surface must not warn: {covered:?}");

    app.world
        .get_component_mut::<NavMeshSurface3D>(surface)
        .unwrap()
        .set_collect_children(false);
    let uncovered = capture_warnings(|| {
        for _ in 0..5 {
            app.update();
        }
    });
    assert_eq!(
        uncovered.len(),
        1,
        "disabling collect_children leaves the surface empty and warns once: {uncovered:?}"
    );

    // An empty NavMeshSource3D (no triangles) still counts as uncovered.
    app.world.add_component(surface, NavMeshSource3D::default());
    app.world.set_active(surface, false);
    app.update();
    app.world.set_active(surface, true);
    let empty_source_warnings = capture_warnings(|| {
        for _ in 0..4 {
            app.update();
        }
    });
    assert_eq!(
        empty_source_warnings.len(),
        1,
        "NavMeshSource3D with no triangles must not suppress the empty-surface warning: {empty_source_warnings:?}"
    );
}
