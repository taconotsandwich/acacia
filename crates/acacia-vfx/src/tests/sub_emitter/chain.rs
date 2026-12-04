//! The one-level chain warns once per sub-emitter when a child effect
//! authors sub-emitters of its own.

use std::cell::RefCell;
use std::sync::Once;

use super::*;

thread_local! {
    static CAPTURED: RefCell<Option<Vec<(tracing::Level, String)>>> = const { RefCell::new(None) };
}

/// The level and message of each event emitted on this thread while `run` runs.
fn logged(run: impl FnOnce()) -> Vec<(tracing::Level, String)> {
    // Global rather than scoped: tracing caches whether a callsite is enabled
    // from the thread that reaches it first, and tests running on other
    // threads reach the same callsites without a subscriber.
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| tracing::subscriber::set_global_default(Logs).unwrap());
    CAPTURED.set(Some(Vec::new()));
    run();
    CAPTURED.take().unwrap()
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

/// The chain-limit warnings among `logs`.
fn chain_warnings(logs: &[(tracing::Level, String)]) -> usize {
    logs.iter()
        .filter(|(level, message)| {
            *level == tracing::Level::WARN && message.contains("sub-emitter chains stop after one level")
        })
        .count()
}

#[test]
fn a_nested_child_warns_once_per_sub_emitter() {
    let parent = parent_effect(1, vec![sub(SubEmitterEventDesc::Birth, child_ref(), 2)]);
    let mut nested = child_effect();
    nested.sub_emitters = vec![sub(SubEmitterEventDesc::Birth, child_ref(), 5)];
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    let logs = logged(|| {
        for _ in 0..3 {
            step(&mut emitter, &parent);
            release_children(&mut emitter, &parent, &[Some(&nested)]);
        }
    });
    assert_eq!(chain_warnings(&logs), 1, "{logs:?}");
}

#[test]
fn a_child_without_sub_emitters_warns_nothing() {
    let parent = parent_effect(1, vec![sub(SubEmitterEventDesc::Birth, child_ref(), 2)]);
    let flat = child_effect();
    let mut emitter = TestCpuSystem::from_ref(AssetRef::nil());

    let logs = logged(|| {
        step(&mut emitter, &parent);
        release_children(&mut emitter, &parent, &[Some(&flat)]);
    });
    assert_eq!(chain_warnings(&logs), 0, "{logs:?}");
    assert_eq!(emitter.sub_emitter_particle_count(), 2, "the child was released");
}
