//! A terrain that loads warns when the frame draws without the terrain
//! G-buffer pass.

use std::cell::RefCell;
use std::sync::Once;

use super::*;

thread_local! {
    static CAPTURED: RefCell<Option<Vec<(tracing::Level, String)>>> = const { RefCell::new(None) };
}

/// The warnings emitted on this thread while `run` runs.
fn warnings(run: impl FnOnce()) -> Vec<String> {
    // Global rather than scoped: tracing caches whether a callsite is enabled
    // from the thread that reaches it first, and tests running on other
    // threads reach the same callsites without a subscriber.
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| tracing::subscriber::set_global_default(Logs).unwrap());
    CAPTURED.set(Some(Vec::new()));
    run();
    CAPTURED
        .take()
        .unwrap()
        .into_iter()
        .filter(|(level, _)| *level == tracing::Level::WARN)
        .map(|(_, message)| message)
        .collect()
}

struct Logs;

impl tracing::Subscriber for Logs {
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
        CAPTURED.with_borrow_mut(|captured| {
            if let Some(captured) = captured {
                let mut message = Message(String::new());
                event.record(&mut message);
                captured.push((*event.metadata().level(), message.0));
            }
        });
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

fn world_with(pipeline: AcaciaRenderer) -> World {
    let mut world = World::new();
    world.insert_resource(pipeline);
    world
}

#[test]
fn a_pipeline_without_the_enabled_gbuffer_pass_warns() {
    let mut disabled = AcaciaRenderer::new();
    disabled.add_feature_enabled(Box::new(AcaciaTerrainGBufferFeature), false);
    for world in [world_with(AcaciaRenderer::new()), world_with(disabled)] {
        let logged = warnings(|| warn_if_terrain_is_not_drawn(&world));
        assert_eq!(logged.len(), 1, "{logged:?}");
        assert!(
            logged[0].contains("only the deferred rendering path draws"),
            "{logged:?}"
        );
    }
}

#[test]
fn a_pipeline_drawing_terrain_or_none_at_all_stays_quiet() {
    let mut drawn = AcaciaRenderer::new();
    drawn.add_feature_enabled(Box::new(AcaciaTerrainGBufferFeature), true);
    for world in [world_with(drawn), World::new()] {
        let logged = warnings(|| warn_if_terrain_is_not_drawn(&world));
        assert!(logged.is_empty(), "{logged:?}");
    }
}

#[test]
fn drain_release_queue_leaves_empty_queue_unchanged() {
    use acacia_ecs::System;
    use acacia_ecs::system::IntoSystem;
    use acacia_ecs::system::param::{Res, ResMut};

    #[derive(Default)]
    struct QueueChanged(bool);
    impl acacia_ecs::Resource for QueueChanged {}

    fn observe(queue: Res<'_, TerrainGpuReleaseQueue>, mut seen: ResMut<'_, QueueChanged>) {
        seen.0 = queue.is_changed();
    }

    let mut world = World::new();
    world.insert_resource(TerrainGpuReleaseQueue::default());
    world.insert_resource(QueueChanged::default());
    let mut observe_sys = observe.into_system();
    observe_sys.initialize(&mut world);

    // First observation consumes the initial insertion stamp.
    observe_sys.run(&mut world);
    assert!(world.resource::<QueueChanged>().0);

    // Draining an empty queue must not touch the resource's change tick.
    drain_terrain_gpu_release_queue_system(&mut world);
    observe_sys.run(&mut world);
    assert!(
        !world.resource::<QueueChanged>().0,
        "idle drain of empty TerrainGpuReleaseQueue must not mark it changed"
    );
}
