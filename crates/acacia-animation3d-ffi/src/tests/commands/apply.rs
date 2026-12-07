use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

struct ErrorCounter(Arc<AtomicUsize>);

impl Subscriber for ErrorCounter {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() == Level::ERROR
    }
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }
    fn record(&self, _: &Id, _: &Record<'_>) {}
    fn record_follows_from(&self, _: &Id, _: &Id) {}
    fn event(&self, event: &Event<'_>) {
        if *event.metadata().level() == Level::ERROR {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

#[test]
fn rejected_deferred_ragdoll_configure_emits_error_log() {
    let mut world = acacia_ecs::World::new();
    let dead = world.spawn();
    world.despawn(dead);
    let errors = Arc::new(AtomicUsize::new(0));
    tracing::subscriber::with_default(ErrorCounter(errors.clone()), || {
        apply(
            &mut world,
            AnimationCommand::ConfigureRagdoll {
                entity: dead,
                root: 0,
                mapping: acacia_animation3d::ragdoll::RagdollMapping::default(),
            },
        );
    });
    assert_eq!(errors.load(Ordering::Relaxed), 1);
}
