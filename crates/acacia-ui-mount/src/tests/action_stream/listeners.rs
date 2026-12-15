use std::sync::{Arc, Mutex};

use acacia_ecs::World;
use acacia_ui_api::{
    UiBool, UiCommandId, UiCommandListener, UiDispatchOutcome, UiDispatchPhase, UiListenerCall, UiListenerHost,
    UiListenerHostKind, UiListenerHosts, UiListenerId, UiListenerOptions,
};

use super::*;

type Calls = Arc<Mutex<Vec<(UiListenerId, UiDispatchPhase, bool)>>>;

struct Host {
    calls: Calls,
    stop: Option<UiListenerId>,
    immediate_stop: Option<UiListenerId>,
}

impl UiListenerHost for Host {
    fn dispatch(&self, _world: &mut World, calls: &[UiListenerCall<'_>], outcome: &mut UiDispatchOutcome) {
        for call in calls {
            let id = call.listener;
            self.calls
                .lock()
                .unwrap()
                .push((id, call.action.dispatch_phase, outcome.default_prevented));
            if !call.options.passive.get() {
                outcome.default_prevented = true;
            }
            if self.stop == Some(id) {
                outcome.propagation_stopped = true;
            }
            if self.immediate_stop == Some(id) {
                outcome.propagation_stopped = true;
                outcome.immediate_propagation_stopped = true;
                break;
            }
        }
    }

    fn remove(&self, _world: &mut World, _listener: UiListenerId) {}
}

fn world(
    options: &[(usize, bool, bool, bool)],
    stop_index: Option<usize>,
    immediate_stop_index: Option<usize>,
) -> (World, u32, Vec<UiListenerId>, Calls) {
    let mut world = World::new();
    let canvas = canvas_entity();
    let state = mounted(concat!(
        r#"<html><body><div id="outer" acacia-on="click" acacia-on-capture="click">"#,
        r#"<div id="middle" acacia-on="click"><div id="inner"></div></div></div></body></html>"#,
    ));
    let nodes = ["outer", "middle", "inner"].map(|id| {
        state
            .dom()
            .nodes
            .iter()
            .position(|node| node.id.as_deref() == Some(id))
            .unwrap() as u32
    });
    let mut store = crate::UIDocumentStore::new();
    store.insert(canvas, state);
    let mut ids = Vec::with_capacity(options.len());
    {
        let state = store.get_mut(canvas).unwrap();
        for (index, &(node, capture, passive, once)) in options.iter().enumerate() {
            let minted = state
                .add_event_listener(UiCommandListener {
                    command: UiCommandId::new(index as u64 + 1),
                    element: state.identify(nodes[node]),
                    listener: UiListenerId::default(),
                    event: UiEventId::Click,
                    phase: UiEventPhase::End,
                    host: UiListenerHostKind::Rust,
                    options: UiListenerOptions {
                        capture: UiBool::new(capture),
                        passive: UiBool::new(passive),
                        once: UiBool::new(once),
                    },
                })
                .unwrap();
            ids.push(minted);
        }
    }
    world.insert_resource(store);
    world.insert_resource(EngineEventQueue::new());
    let calls = Calls::default();
    let mut hosts = UiListenerHosts::default();
    hosts.set(
        UiListenerHostKind::Rust,
        Host {
            calls: Arc::clone(&calls),
            stop: stop_index.map(|index| ids[index]),
            immediate_stop: immediate_stop_index.map(|index| ids[index]),
        },
    );
    world.insert_resource(hosts);
    (world, nodes[2], ids, calls)
}

fn dispatch(world: &mut World, node: u32) -> UiDispatchOutcome {
    let store = world.resource::<crate::UIDocumentStore>();
    let mut queue = world.resources().borrow_mut::<EngineEventQueue>().unwrap();
    let mut sink = crate::UIActionSink::new(&mut queue);
    assert!(sink.push_node(
        store.get(canvas_entity()).unwrap(),
        canvas_entity(),
        node,
        0,
        UiEventId::Click.at(UiEventPhase::End),
        UiActionModifiers::EMPTY,
        UiActionPayload::new(UiActionPayloadData::Pointer(facts(0.0, 0.0))),
    ));
    drop(queue);
    drop(store);
    crate::action_events::dispatch::dispatch_next(world).unwrap().2
}

#[test]
fn code_and_record_listeners_share_the_path_and_once_is_consumed() {
    use UiDispatchPhase::{Bubble, Capture, Target};
    let (mut world, node, ids, calls) = world(
        &[
            (0, true, true, true),
            (1, true, true, false),
            (2, true, false, false),
            (2, false, true, false),
            (0, false, true, false),
        ],
        None,
        None,
    );
    assert!(dispatch(&mut world, node).default_prevented);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            (ids[0], Capture, false),
            (ids[1], Capture, false),
            (ids[2], Target, false),
            (ids[3], Target, true),
            (ids[4], Bubble, true),
        ]
    );
    let records: Vec<_> = world
        .resource::<EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .map(|record| record.event.dispatch_phase)
        .collect();
    assert_eq!(records, [Capture, Target, Bubble, Bubble]);
    calls.lock().unwrap().clear();
    dispatch(&mut world, node);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            (ids[1], Capture, false),
            (ids[2], Target, false),
            (ids[3], Target, true),
            (ids[4], Bubble, true),
        ]
    );

    // Firing the once listener released its handle-table slot: a new listener reuses
    // that slot at the next generation and removing the consumed id returns false.
    let store = world.resource_mut::<crate::UIDocumentStore>();
    let outer = store.get(canvas_entity()).unwrap().element_handle("outer").unwrap();
    assert!(
        !store
            .remove_event_listener(acacia_ui_api::UiCommandListenerId {
                command: UiCommandId::new(99),
                element: outer,
                listener: ids[0],
                host: UiListenerHostKind::Rust,
            })
            .unwrap()
    );
    let reused = store
        .get_mut(canvas_entity())
        .unwrap()
        .add_event_listener(UiCommandListener {
            command: UiCommandId::new(100),
            element: outer,
            listener: UiListenerId::default(),
            event: UiEventId::Click,
            phase: UiEventPhase::End,
            host: UiListenerHostKind::Rust,
            options: UiListenerOptions {
                capture: UiBool::FALSE,
                passive: UiBool::TRUE,
                once: UiBool::FALSE,
            },
        })
        .unwrap();
    assert_eq!(reused.value() as u32, ids[0].value() as u32);
    assert_eq!((reused.value() >> 32) as u32, ((ids[0].value() >> 32) as u32) + 1);
}

#[test]
fn a_stop_finishes_the_node_and_an_immediate_stop_skips_its_later_listeners() {
    for (stop_index, immediate_stop_index, expected_indices) in
        [(Some(0), None, &[0, 1][..]), (None, Some(0), &[0][..])]
    {
        let (mut world, node, ids, calls) = world(
            &[(1, true, true, false), (1, true, true, false), (2, false, true, false)],
            stop_index,
            immediate_stop_index,
        );
        let outcome = dispatch(&mut world, node);
        assert!(outcome.propagation_stopped);
        assert!(!outcome.default_prevented);
        let expected: Vec<_> = expected_indices.iter().map(|&index| ids[index]).collect();
        assert_eq!(
            calls.lock().unwrap().iter().map(|call| call.0).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(world.resource::<EngineEventQueue>().current_frame_ui_actions().len(), 1);
    }
}

#[test]
fn generational_listener_ids_retire_on_remove_and_reuse_slots_at_next_generation() {
    let mut store = crate::UIDocumentStore::new();
    let canvas = canvas_entity();
    store.insert(
        canvas,
        mounted(r#"<html><body><div id="a"></div><div id="b"></div></body></html>"#),
    );
    let (a, b) = {
        let state = store.get(canvas).unwrap();
        (state.element_handle("a").unwrap(), state.element_handle("b").unwrap())
    };
    let first = store
        .get_mut(canvas)
        .unwrap()
        .add_event_listener(UiCommandListener {
            command: UiCommandId::new(1),
            element: a,
            listener: UiListenerId::default(),
            event: UiEventId::Click,
            phase: UiEventPhase::End,
            host: UiListenerHostKind::Rust,
            options: UiListenerOptions {
                capture: UiBool::FALSE,
                passive: UiBool::FALSE,
                once: UiBool::FALSE,
            },
        })
        .unwrap();
    assert_ne!(first.value(), 0);
    assert!(store.owns_listener(canvas, a, UiListenerHostKind::Rust, first));
    assert!(!store.owns_listener(canvas, b, UiListenerHostKind::Rust, first));
    assert!(!store.owns_listener(canvas, a, UiListenerHostKind::Managed, first));
    // Wrong element and wrong host cannot remove the listener.
    assert!(
        !store
            .remove_event_listener(acacia_ui_api::UiCommandListenerId {
                command: UiCommandId::new(2),
                element: b,
                listener: first,
                host: UiListenerHostKind::Rust,
            })
            .unwrap()
    );
    assert!(
        !store
            .remove_event_listener(acacia_ui_api::UiCommandListenerId {
                command: UiCommandId::new(3),
                element: a,
                listener: first,
                host: UiListenerHostKind::Managed,
            })
            .unwrap()
    );
    // Exact match removes once; a second remove is rejected as stale.
    assert!(
        store
            .remove_event_listener(acacia_ui_api::UiCommandListenerId {
                command: UiCommandId::new(4),
                element: a,
                listener: first,
                host: UiListenerHostKind::Rust,
            })
            .unwrap()
    );
    assert!(
        !store
            .remove_event_listener(acacia_ui_api::UiCommandListenerId {
                command: UiCommandId::new(5),
                element: a,
                listener: first,
                host: UiListenerHostKind::Rust,
            })
            .unwrap()
    );
    // The next add reuses the retired slot with an incremented generation.
    let second = store
        .get_mut(canvas)
        .unwrap()
        .add_event_listener(UiCommandListener {
            command: UiCommandId::new(6),
            element: a,
            listener: UiListenerId::default(),
            event: UiEventId::Click,
            phase: UiEventPhase::End,
            host: UiListenerHostKind::Managed,
            options: UiListenerOptions {
                capture: UiBool::FALSE,
                passive: UiBool::FALSE,
                once: UiBool::FALSE,
            },
        })
        .unwrap();
    assert_ne!(first, second);
    assert_eq!(second.value() as u32, first.value() as u32);
    assert_eq!((second.value() >> 32) as u32, ((first.value() >> 32) as u32) + 1);
}

#[test]
fn canvas_unmount_and_document_replacement_release_listener_slots_and_notify_hosts() {
    struct RecordingHost(Arc<Mutex<Vec<UiListenerId>>>);

    impl UiListenerHost for RecordingHost {
        fn dispatch(&self, _world: &mut World, _calls: &[UiListenerCall<'_>], _outcome: &mut UiDispatchOutcome) {}

        fn remove(&self, _world: &mut World, listener: UiListenerId) {
            self.0.lock().unwrap().push(listener);
        }
    }

    let mut world = World::new();
    let mut store = crate::UIDocumentStore::new();
    let canvas_a = world.spawn();
    let canvas_b = world.spawn();
    store.insert(canvas_a, mounted(r#"<html><body><div id="a"></div></body></html>"#));
    store.insert(canvas_b, mounted(r#"<html><body><div id="b"></div></body></html>"#));
    let a = store.get(canvas_a).unwrap().element_handle("a").unwrap();
    let b = store.get(canvas_b).unwrap().element_handle("b").unwrap();

    let id_a = store
        .get_mut(canvas_a)
        .unwrap()
        .add_event_listener(UiCommandListener {
            command: UiCommandId::new(1),
            element: a,
            listener: UiListenerId::default(),
            event: UiEventId::Click,
            phase: UiEventPhase::End,
            host: UiListenerHostKind::Rust,
            options: UiListenerOptions {
                capture: UiBool::FALSE,
                passive: UiBool::FALSE,
                once: UiBool::FALSE,
            },
        })
        .unwrap();

    // Direct document replacement retires the old document's listener slots.
    let reloaded_doc = crate::test_support::document(r#"<html><body><div id="a2"></div></body></html>"#);
    let retired =
        crate::systems::canvas_sync::replace_canvas_state_document(store.get_mut(canvas_a).unwrap(), &reloaded_doc);
    assert_eq!(retired, vec![(UiListenerHostKind::Rust, id_a)]);
    assert!(!store.owns_listener(canvas_a, a, UiListenerHostKind::Rust, id_a));

    // Registering on canvas_b reuses the retired slot at the next generation.
    let id_b = store
        .get_mut(canvas_b)
        .unwrap()
        .add_event_listener(UiCommandListener {
            command: UiCommandId::new(2),
            element: b,
            listener: UiListenerId::default(),
            event: UiEventId::Click,
            phase: UiEventPhase::End,
            host: UiListenerHostKind::Rust,
            options: UiListenerOptions {
                capture: UiBool::FALSE,
                passive: UiBool::FALSE,
                once: UiBool::FALSE,
            },
        })
        .unwrap();
    assert_eq!(id_b.value() as u32, id_a.value() as u32);
    assert_eq!((id_b.value() >> 32) as u32, ((id_a.value() >> 32) as u32) + 1);

    // Unmounting via ui_canvas_sync_system retires slots and notifies UiListenerHosts.
    let removed = Arc::new(Mutex::new(Vec::new()));
    let mut hosts = UiListenerHosts::default();
    hosts.set(UiListenerHostKind::Rust, RecordingHost(Arc::clone(&removed)));
    world.insert_resource(hosts);
    world.insert_resource(store);
    crate::systems::canvas_sync::ui_canvas_sync_system(&mut world);

    assert_eq!(*removed.lock().unwrap(), vec![id_b]);
    let store = world.resource_mut::<crate::UIDocumentStore>();
    assert!(!store.owns_listener(canvas_b, b, UiListenerHostKind::Rust, id_b));

    // Re-mounting a fresh canvas reuses the unmounted slot at generation + 1.
    let canvas_c = acacia_core::Entity::new(99, 1);
    store.insert(canvas_c, mounted(r#"<html><body><div id="c"></div></body></html>"#));
    let c = store.get(canvas_c).unwrap().element_handle("c").unwrap();
    let id_c = store
        .get_mut(canvas_c)
        .unwrap()
        .add_event_listener(UiCommandListener {
            command: UiCommandId::new(3),
            element: c,
            listener: UiListenerId::default(),
            event: UiEventId::Click,
            phase: UiEventPhase::End,
            host: UiListenerHostKind::Managed,
            options: UiListenerOptions {
                capture: UiBool::FALSE,
                passive: UiBool::FALSE,
                once: UiBool::FALSE,
            },
        })
        .unwrap();
    assert_eq!(id_c.value() as u32, id_b.value() as u32);
    assert_eq!((id_c.value() >> 32) as u32, ((id_b.value() >> 32) as u32) + 1);
}

#[test]
fn replacing_a_document_directly_notifies_listener_hosts() {
    struct RecordingHost(Arc<Mutex<Vec<UiListenerId>>>);

    impl UiListenerHost for RecordingHost {
        fn dispatch(&self, _world: &mut World, _calls: &[UiListenerCall<'_>], _outcome: &mut UiDispatchOutcome) {}

        fn remove(&self, _world: &mut World, listener: UiListenerId) {
            self.0.lock().unwrap().push(listener);
        }
    }

    let mut world = World::new();
    let rust_removed = Arc::new(Mutex::new(Vec::new()));
    let managed_removed = Arc::new(Mutex::new(Vec::new()));
    let mut hosts = UiListenerHosts::default();
    hosts.set(UiListenerHostKind::Rust, RecordingHost(Arc::clone(&rust_removed)));
    hosts.set(UiListenerHostKind::Managed, RecordingHost(Arc::clone(&managed_removed)));
    world.insert_resource(hosts);

    let mut store = crate::UIDocumentStore::new();
    let canvas = world.spawn();
    store.insert(canvas, mounted(r#"<html><body><div id="target"></div></body></html>"#));
    let initial_doc = store.get(canvas).unwrap().document.as_ref().clone();
    let target = store.get(canvas).unwrap().element_handle("target").unwrap();
    let rust_id = store
        .get_mut(canvas)
        .unwrap()
        .add_event_listener(UiCommandListener {
            command: UiCommandId::new(1),
            element: target,
            listener: UiListenerId::default(),
            event: UiEventId::Click,
            phase: UiEventPhase::End,
            host: UiListenerHostKind::Rust,
            options: UiListenerOptions {
                capture: UiBool::FALSE,
                passive: UiBool::FALSE,
                once: UiBool::FALSE,
            },
        })
        .unwrap();
    let managed_id = store
        .get_mut(canvas)
        .unwrap()
        .add_event_listener(UiCommandListener {
            command: UiCommandId::new(2),
            element: target,
            listener: UiListenerId::default(),
            event: UiEventId::Click,
            phase: UiEventPhase::End,
            host: UiListenerHostKind::Managed,
            options: UiListenerOptions {
                capture: UiBool::FALSE,
                passive: UiBool::FALSE,
                once: UiBool::FALSE,
            },
        })
        .unwrap();
    world.insert_resource(store);

    // Replacing with an identical document keeps listeners intact and notifies no host.
    let retired = crate::systems::replace_canvas_state_document(
        world.resource_mut::<crate::UIDocumentStore>().get_mut(canvas).unwrap(),
        &initial_doc,
    );
    crate::systems::notify_retired_listeners(&mut world, &retired);
    assert!(retired.is_empty());
    assert!(rust_removed.lock().unwrap().is_empty());
    assert!(managed_removed.lock().unwrap().is_empty());

    // Replacing with a changed document retires slots and notifies each host.
    let changed_doc = crate::test_support::document(r#"<html><body><div id="replaced"></div></body></html>"#);
    let retired = crate::systems::replace_canvas_state_document(
        world.resource_mut::<crate::UIDocumentStore>().get_mut(canvas).unwrap(),
        &changed_doc,
    );
    crate::systems::notify_retired_listeners(&mut world, &retired);

    assert_eq!(*rust_removed.lock().unwrap(), vec![rust_id]);
    assert_eq!(*managed_removed.lock().unwrap(), vec![managed_id]);
    let store = world.resource::<crate::UIDocumentStore>();
    assert!(!store.owns_listener(canvas, target, UiListenerHostKind::Rust, rust_id));
    assert!(!store.owns_listener(canvas, target, UiListenerHostKind::Managed, managed_id));
}
