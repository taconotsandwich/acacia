use std::sync::{Arc, Mutex};

use super::*;
use acacia_ui_api::{
    UIDispatchOutcome, UIDispatchPhase, UIElementId, UIListenerCall, UIListenerCallback, UIListenerHostKind,
    UIListenerOptions,
};
use acacia_ui_mount::UIActionQueueExt;
use acacia_window::WindowInputFrames;

pub(crate) type Delivered = Arc<
    Mutex<
        Vec<(
            Entity,
            UIElementId,
            UIElementId,
            UIDispatchPhase,
            UIEventId,
            UIEventPhase,
        )>,
    >,
>;

struct TestListener {
    node: Entity,
    stop: bool,
    log: Delivered,
}

impl UIListenerCallback for TestListener {
    fn call(&self, _world: &mut World, call: UIListenerCall<'_>, outcome: &mut UIDispatchOutcome) {
        self.log.lock().unwrap().push((
            self.node,
            call.action.source,
            call.action.origin,
            call.action.dispatch_phase,
            call.action.event,
            call.action.phase,
        ));
        if self.stop {
            outcome.propagation_stopped = true;
        }
    }

    fn owner(&self) -> UIListenerHostKind {
        UIListenerHostKind::Engine
    }
}

pub(crate) fn listen(world: &mut World, node: Entity, event_type: &str, capture: bool, stop: bool, log: &Delivered) {
    let canvas = *world.resource::<UIDocumentStore>().iter().next().unwrap().0;
    with_canvas_mut(world, canvas, |world, state| {
        let target = state.identify(node);
        state
            .add_event_listener(
                world,
                target,
                event_type,
                UIListenerOptions {
                    capture: capture.into(),
                    passive: true.into(),
                    once: false.into(),
                },
                Arc::new(TestListener {
                    node,
                    stop,
                    log: Arc::clone(log),
                }),
            )
            .unwrap();
    });
}

pub fn a_listening_ancestor_receives_a_copy_naming_where_it_happened() {
    let (mut world, [outer, _, inner]) = nested();
    let log: Delivered = Arc::default();
    listen(&mut world, outer, "click", false, false, &log);

    let clicks = click(&mut world, UIEventId::Click);

    let (outer_id, inner_id) = (element(&world, outer), element(&world, inner));
    assert_eq!(
        clicks,
        [(inner, inner_id, inner_id)],
        "EngineEventQueue records one target event"
    );
    let heard = log.lock().unwrap();
    assert_eq!(
        *heard,
        [(
            outer,
            outer_id,
            inner_id,
            UIDispatchPhase::Bubble,
            UIEventId::Click,
            UIEventPhase::End,
        )]
    );
}

pub fn an_element_an_event_stops_at_hears_it_and_ends_the_way_up() {
    let (mut world, [outer, middle, inner]) = nested();
    let log: Delivered = Arc::default();
    listen(&mut world, outer, "click", false, false, &log);
    listen(&mut world, middle, "click", false, true, &log);
    listen(&mut world, inner, "click", false, false, &log);

    let _ = click(&mut world, UIEventId::Click);

    let nodes: Vec<_> = log.lock().unwrap().iter().map(|entry| entry.0).collect();
    assert_eq!(nodes, [inner, middle]);
}

/// Mount three nested elements (`#outer > #middle > #inner`), outermost first.
pub(crate) fn nested() -> (World, [Entity; 3]) {
    let markup = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#outer, #middle, #inner { width: 200px; height: 200px; }
</style></head><body><div id="outer"><div id="middle"><div id="inner"></div></div></div></body></html>"#;
    let (world, entity) = input_canvas(markup, 200, 200);
    let nodes = ["#outer", "#middle", "#inner"].map(|id| node_index(&world, entity, id));
    (world, nodes)
}

/// Click the innermost element and answer where each target record of `event`
/// was written in `EngineEventQueue`.
pub(crate) fn click(world: &mut World, event: UIEventId) -> Vec<(Entity, UIElementId, UIElementId)> {
    for pressed in [true, false] {
        world.resource_mut::<WindowInputFrames>().drive_pointer(
            PRIMARY_WINDOW_ID,
            [10.0, 10.0],
            if pressed { &["LeftButton"] } else { &[] },
        );
    }
    route_frame(world);
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.event == event)
        .map(|record| (record.node, record.event.source, record.event.origin))
        .collect()
}

pub(crate) fn element(world: &World, node: Entity) -> UIElementId {
    let store = world.resource::<UIDocumentStore>();
    let (_, state) = store.iter().next().unwrap();
    state.identify(node)
}
