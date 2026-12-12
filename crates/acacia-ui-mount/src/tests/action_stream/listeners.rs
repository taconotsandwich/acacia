use std::sync::{Arc, Mutex};

use acacia_ecs::World;
use acacia_ui_api::{
    UiBool, UiCommandId, UiCommandListener, UiDispatchOutcome, UiDispatchPhase, UiListenerCall, UiListenerHost,
    UiListenerHostKind, UiListenerHosts, UiListenerId, UiListenerOptions,
};

use super::*;

type Calls = Arc<Mutex<Vec<(u64, UiDispatchPhase, bool)>>>;

struct Host(Calls);

impl UiListenerHost for Host {
    fn dispatch(&self, _world: &mut World, calls: &[UiListenerCall<'_>], outcome: &mut UiDispatchOutcome) {
        for call in calls {
            let id = call.listener.get();
            self.0
                .lock()
                .unwrap()
                .push((id, call.action.dispatch_phase, outcome.default_prevented));
            if !call.options.passive.get() {
                outcome.default_prevented = true;
            }
            if id == 6 {
                outcome.propagation_stopped = true;
            }
            if id == 8 {
                outcome.propagation_stopped = true;
                outcome.immediate_propagation_stopped = true;
                break;
            }
        }
    }

    fn remove(&self, _world: &mut World, _listener: UiListenerId) {}
}

fn world(options: &[(u64, usize, bool, bool, bool)]) -> (World, u32, Calls) {
    let mut world = World::new();
    let canvas = canvas_entity();
    let mut state = mounted(concat!(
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
    for &(id, node, capture, passive, once) in options {
        state
            .add_event_listener(UiCommandListener {
                command: UiCommandId::new(id),
                element: state.identify(nodes[node]),
                listener: UiListenerId::new(id),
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
    }
    let mut store = crate::UiDocumentStore::new();
    store.insert(canvas, state);
    world.insert_resource(store);
    world.insert_resource(EngineEventQueue::new());
    let calls = Calls::default();
    let mut hosts = UiListenerHosts::default();
    hosts.set(UiListenerHostKind::Rust, Host(Arc::clone(&calls)));
    world.insert_resource(hosts);
    (world, nodes[2], calls)
}

fn dispatch(world: &mut World, node: u32) -> UiDispatchOutcome {
    let store = world.resource::<crate::UiDocumentStore>();
    let mut queue = world.resources().borrow_mut::<EngineEventQueue>().unwrap();
    let mut sink = crate::UiActionSink::new(&mut queue);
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
    let (mut world, node, calls) = world(&[
        (1, 0, true, true, true),
        (2, 1, true, true, false),
        (3, 2, true, false, false),
        (4, 2, false, true, false),
        (5, 0, false, true, false),
    ]);
    assert!(dispatch(&mut world, node).default_prevented);
    assert_eq!(
        *calls.lock().unwrap(),
        [
            (1, Capture, false),
            (2, Capture, false),
            (3, Target, false),
            (4, Target, true),
            (5, Bubble, true),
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
            (2, Capture, false),
            (3, Target, false),
            (4, Target, true),
            (5, Bubble, true),
        ]
    );
}

#[test]
fn a_stop_finishes_the_node_and_an_immediate_stop_skips_its_later_listeners() {
    for (stop, expected) in [(6, &[6, 7][..]), (8, &[8][..])] {
        let (mut world, node, calls) = world(&[
            (stop, 1, true, true, false),
            (7, 1, true, true, false),
            (4, 2, false, true, false),
        ]);
        let outcome = dispatch(&mut world, node);
        assert!(outcome.propagation_stopped);
        assert!(!outcome.default_prevented);
        assert_eq!(
            calls.lock().unwrap().iter().map(|call| call.0).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(world.resource::<EngineEventQueue>().current_frame_ui_actions().len(), 1);
    }
}
