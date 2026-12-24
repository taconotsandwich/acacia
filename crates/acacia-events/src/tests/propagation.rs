use alloc::vec;
use alloc::vec::Vec;

use crate::{DispatchPhase, ListenerId, ListenerOptions, ListenerSlots, PropagationOutcome, propagate};

#[test]
fn propagate_walks_capture_target_and_bubble_in_dom_order() {
    let ancestors = [2u32, 1u32]; // parent = 2, root = 1
    let mut trace = Vec::new();
    let outcome = propagate(&ancestors, 3u32, true, |node, phase, capture, _| {
        trace.push((node, phase, capture));
    });
    assert_eq!(outcome, PropagationOutcome::default());
    assert_eq!(
        trace,
        vec![
            (1, DispatchPhase::Capture, true),
            (2, DispatchPhase::Capture, true),
            (3, DispatchPhase::Target, true),
            (3, DispatchPhase::Target, false),
            (2, DispatchPhase::Bubble, false),
            (1, DispatchPhase::Bubble, false),
        ]
    );
}

#[test]
fn non_bubbling_event_skips_bubble_phase_after_target() {
    let ancestors = [2u32, 1u32];
    let mut trace = Vec::new();
    propagate(&ancestors, 3u32, false, |node, phase, capture, _| {
        trace.push((node, phase, capture));
    });
    assert_eq!(
        trace,
        vec![
            (1, DispatchPhase::Capture, true),
            (2, DispatchPhase::Capture, true),
            (3, DispatchPhase::Target, true),
            (3, DispatchPhase::Target, false),
        ]
    );
}

#[test]
fn stop_propagation_on_capture_halts_before_descendants_and_target() {
    let ancestors = [2u32, 1u32];
    let mut trace = Vec::new();
    let outcome = propagate(&ancestors, 3u32, true, |node, phase, capture, outcome| {
        trace.push((node, phase, capture));
        if node == 1 && phase == DispatchPhase::Capture {
            outcome.stop_propagation();
        }
    });
    assert!(outcome.propagation_stopped);
    assert!(!outcome.immediate_propagation_stopped);
    assert_eq!(trace, vec![(1, DispatchPhase::Capture, true)]);
}

#[test]
fn stop_immediate_propagation_on_target_capture_skips_target_bubble() {
    let ancestors = [2u32, 1u32];
    let mut trace = Vec::new();
    let outcome = propagate(&ancestors, 3u32, true, |node, phase, capture, outcome| {
        trace.push((node, phase, capture));
        if node == 3 && capture {
            outcome.stop_immediate_propagation();
        }
    });
    assert!(outcome.propagation_stopped);
    assert!(outcome.immediate_propagation_stopped);
    assert_eq!(
        trace,
        vec![
            (1, DispatchPhase::Capture, true),
            (2, DispatchPhase::Capture, true),
            (3, DispatchPhase::Target, true),
        ]
    );
}

#[test]
fn prevent_default_respects_cancelable_and_passive() {
    let mut outcome = PropagationOutcome::default();
    outcome.prevent_default(false, false);
    assert!(!outcome.default_prevented);

    outcome.prevent_default(true, true);
    assert!(!outcome.default_prevented);

    outcome.prevent_default(true, false);
    assert!(outcome.default_prevented);
}

#[test]
fn listener_slots_store_remove_and_sweep_by_owner_and_once() {
    assert_eq!(ListenerId::from_raw(0), None);

    let mut slots: ListenerSlots<u32, &'static str> = ListenerSlots::new();
    assert!(slots.is_empty());

    let a = slots.add(10, "click", ListenerOptions::default(), 1, "a");
    let b = slots.add(
        10,
        "click",
        ListenerOptions {
            capture: true,
            passive: true,
            once: true,
        },
        2,
        "b",
    );
    let c = slots.add(20, "keydown", ListenerOptions::default(), 1, "c");

    assert_ne!(a, b);
    assert_eq!(slots.len(), 3);
    assert!(slots.has_any_for_type("click"));
    assert!(slots.has_any_for_type("keydown"));
    assert!(!slots.has_any_for_type("wheel"));
    assert!(slots.has_listener(10, "click", Some(false), true));
    assert!(!slots.has_listener(10, "click", Some(true), true));
    assert!(slots.has_listener(10, "click", Some(true), false));

    assert!(slots.take_if_live(10, b, true));
    assert!(!slots.take_if_live(10, b, true));
    assert_eq!(slots.len(), 2);

    slots.remove_owner(1);
    assert!(slots.is_empty());
    assert!(!slots.remove(20, c));
}

#[cfg(feature = "ecs")]
mod ecs_tests {
    use alloc::sync::Arc;
    use alloc::vec;
    use alloc::vec::Vec;
    use core::any::Any;
    use std::sync::Mutex;

    use acacia_core::Entity;
    use acacia_ecs::{Parent, World};

    use crate::{
        DispatchPhase, EntityEventCallback, EntityEventContext, EventListeners, ListenerId, ListenerOptions,
        PropagationOutcome, ancestor_chain, dispatch_on_parent_chain, install_entity_listener_cleanup,
    };

    type EventLog = Arc<Mutex<Vec<(&'static str, DispatchPhase, Entity, Entity)>>>;
    type ActionFn = Box<dyn Fn(&mut World, &mut PropagationOutcome) + Send + Sync>;

    struct RecordCallback {
        label: &'static str,
        log: EventLog,
        action: Option<ActionFn>,
    }

    impl EntityEventCallback for RecordCallback {
        fn call(
            &self,
            world: &mut World,
            _event: &dyn Any,
            context: EntityEventContext,
            outcome: &mut PropagationOutcome,
        ) {
            self.log
                .lock()
                .unwrap()
                .push((self.label, context.phase, context.target, context.current_target));
            if let Some(action) = &self.action {
                action(world, outcome);
            }
        }
    }

    fn recorder(label: &'static str, log: &EventLog) -> Arc<dyn EntityEventCallback> {
        Arc::new(RecordCallback {
            label,
            log: Arc::clone(log),
            action: None,
        })
    }

    #[test]
    fn parent_chain_dispatch_orders_capture_target_bubble_and_honors_once_and_stop() {
        let mut world = World::new();
        install_entity_listener_cleanup(&mut world);

        let root = world.spawn();
        let mid = world.spawn();
        let leaf = world.spawn();
        world.insert(mid, Parent(root));
        world.insert(leaf, Parent(mid));

        assert_eq!(ancestor_chain(&world, leaf), vec![mid, root]);

        let log = Arc::new(Mutex::new(Vec::new()));
        {
            let mut listeners = EventListeners::ensure_mut(&mut world);
            listeners.add(
                root,
                "click",
                ListenerOptions {
                    capture: true,
                    passive: false,
                    once: false,
                },
                1,
                recorder("root-cap", &log),
            );
            listeners.add(
                mid,
                "click",
                ListenerOptions {
                    capture: true,
                    passive: false,
                    once: true,
                },
                1,
                recorder("mid-cap-once", &log),
            );
            listeners.add(
                leaf,
                "click",
                ListenerOptions {
                    capture: false,
                    passive: false,
                    once: false,
                },
                1,
                Arc::new(RecordCallback {
                    label: "leaf-cancel",
                    log: Arc::clone(&log),
                    action: Some(Box::new(|_, outcome| {
                        outcome.prevent_default(true, false);
                    })),
                }),
            );
            listeners.add(
                mid,
                "click",
                ListenerOptions {
                    capture: false,
                    passive: false,
                    once: false,
                },
                1,
                Arc::new(RecordCallback {
                    label: "mid-stop",
                    log: Arc::clone(&log),
                    action: Some(Box::new(|_, outcome| {
                        outcome.stop_propagation();
                    })),
                }),
            );
            listeners.add(
                root,
                "click",
                ListenerOptions {
                    capture: false,
                    passive: false,
                    once: false,
                },
                1,
                recorder("root-bubble-blocked", &log),
            );
        }

        let first = dispatch_on_parent_chain(&mut world, leaf, "click", true, &());
        assert!(first.default_prevented);
        assert!(first.propagation_stopped);
        assert_eq!(
            *log.lock().unwrap(),
            vec![
                ("root-cap", DispatchPhase::Capture, leaf, root),
                ("mid-cap-once", DispatchPhase::Capture, leaf, mid),
                ("leaf-cancel", DispatchPhase::Target, leaf, leaf),
                ("mid-stop", DispatchPhase::Bubble, leaf, mid),
            ]
        );

        log.lock().unwrap().clear();
        let _ = dispatch_on_parent_chain(&mut world, leaf, "click", true, &());
        let labels: Vec<&'static str> = log.lock().unwrap().iter().map(|entry| entry.0).collect();
        assert_eq!(labels, vec!["root-cap", "leaf-cancel", "mid-stop"]);
    }

    #[test]
    fn despawning_entity_clears_its_listener_slots() {
        let mut world = World::new();
        install_entity_listener_cleanup(&mut world);

        let parent = world.spawn();
        let child = world.spawn();
        world.insert(child, Parent(parent));

        let log = Arc::new(Mutex::new(Vec::new()));
        {
            let mut listeners = EventListeners::ensure_mut(&mut world);
            listeners.add(parent, "click", ListenerOptions::default(), 1, recorder("parent", &log));
            listeners.add(child, "click", ListenerOptions::default(), 1, recorder("child", &log));
            assert_eq!(listeners.len(), 2);
        }

        world.despawn(child);
        assert_eq!(world.resource::<EventListeners>().len(), 1);
        assert!(world.resource::<EventListeners>().on(child).is_empty());

        world.despawn(parent);
        assert!(world.resource::<EventListeners>().is_empty());
    }

    #[test]
    fn removing_sibling_and_adding_during_dispatch_follow_dom_rules() {
        let mut world = World::new();
        install_entity_listener_cleanup(&mut world);

        let target = world.spawn();
        let log = Arc::new(Mutex::new(Vec::new()));
        let second_slot: Arc<Mutex<Option<ListenerId>>> = Arc::new(Mutex::new(None));
        let second_slot_ref = Arc::clone(&second_slot);
        let log_for_added = Arc::clone(&log);

        {
            let mut listeners = EventListeners::ensure_mut(&mut world);
            listeners.add(
                target,
                "click",
                ListenerOptions::default(),
                1,
                Arc::new(RecordCallback {
                    label: "first",
                    log: Arc::clone(&log),
                    action: Some(Box::new(move |world, _| {
                        let id = second_slot_ref.lock().unwrap().unwrap();
                        let mut listeners = EventListeners::ensure_mut(world);
                        listeners.remove(target, id);
                        listeners.add(
                            target,
                            "click",
                            ListenerOptions::default(),
                            1,
                            recorder("added-late", &log_for_added),
                        );
                    })),
                }),
            );
            let id = listeners.add(
                target,
                "click",
                ListenerOptions::default(),
                1,
                recorder("removed-sibling", &log),
            );
            *second_slot.lock().unwrap() = Some(id);
        }

        dispatch_on_parent_chain(&mut world, target, "click", true, &());
        let first_labels: Vec<&'static str> = log.lock().unwrap().iter().map(|entry| entry.0).collect();
        assert_eq!(first_labels, vec!["first"]);

        log.lock().unwrap().clear();
        dispatch_on_parent_chain(&mut world, target, "click", true, &());
        let second_labels: Vec<&'static str> = log.lock().unwrap().iter().map(|entry| entry.0).collect();
        assert_eq!(second_labels, vec!["first", "added-late"]);
    }

    #[test]
    fn event_listeners_contains_has_any_on_and_remove_where() {
        let mut world = World::new();
        let a = world.spawn();
        let b = world.spawn();
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut listeners = EventListeners::ensure_mut(&mut world);
        assert!(!listeners.has_any_on(a));
        let id_a = listeners.add(a, "click", ListenerOptions::default(), 10, recorder("a", &log));
        let id_b = listeners.add(b, "click", ListenerOptions::default(), 20, recorder("b", &log));
        assert!(listeners.has_any_on(a));
        assert!(listeners.contains(a, id_a));
        assert!(!listeners.contains(a, id_b));
        listeners.remove_where(|slot| slot.owner == 10);
        assert!(!listeners.has_any_on(a));
        assert!(!listeners.contains(a, id_a));
        assert!(listeners.contains(b, id_b));
    }
}
