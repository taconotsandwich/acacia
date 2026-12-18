use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use acacia_ecs::World;
use acacia_ui_api::{
    UIBool, UICommandId, UICommandListenerId, UIDispatchOutcome, UIDispatchPhase, UIListenerCall, UIListenerCallback,
    UIListenerHostKind, UIListenerId, UIListenerOptions,
};

use super::*;

/// Calls made, by listener index: the dispatch phase and whether the default
/// was already prevented.
pub(super) type Calls = Arc<Mutex<Vec<(usize, UIDispatchPhase, bool)>>>;
/// How many test listeners were released.
pub(super) type Drops = Arc<AtomicUsize>;
/// What a test listener does to the world when called.
pub(super) type Act = Box<dyn Fn(&mut World) + Send + Sync>;

/// Counts one release in its counter when the listener holding it drops.
pub(super) struct Release(pub(super) Drops);

impl Drop for Release {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// A test listener: records each call, prevents the default unless passive,
/// stops as told, runs `act`, and counts its own release in `_release`.
pub(super) struct Recorder {
    pub(super) index: usize,
    pub(super) owner: UIListenerHostKind,
    pub(super) instance: Option<u64>,
    pub(super) calls: Calls,
    pub(super) _release: Release,
    pub(super) stop: bool,
    pub(super) immediate_stop: bool,
    pub(super) act: Option<Act>,
}

impl Recorder {
    pub(super) fn new(index: usize) -> Self {
        Self {
            index,
            owner: UIListenerHostKind::Engine,
            instance: None,
            calls: Calls::default(),
            _release: Release(Drops::default()),
            stop: false,
            immediate_stop: false,
            act: None,
        }
    }

    pub(super) fn build(self) -> Arc<dyn UIListenerCallback> {
        Arc::new(self)
    }
}

impl UIListenerCallback for Recorder {
    fn call(&self, world: &mut World, call: UIListenerCall<'_>, outcome: &mut UIDispatchOutcome) {
        self.calls
            .lock()
            .unwrap()
            .push((self.index, call.action.dispatch_phase, outcome.default_prevented));
        if !call.options.passive.get() {
            outcome.default_prevented = true;
        }
        if self.stop {
            outcome.propagation_stopped = true;
        }
        if self.immediate_stop {
            outcome.propagation_stopped = true;
            outcome.immediate_propagation_stopped = true;
        }
        if let Some(act) = &self.act {
            act(world);
        }
    }

    fn owner(&self) -> UIListenerHostKind {
        self.owner
    }

    fn owner_instance(&self) -> Option<u64> {
        self.instance
    }
}

const PATH: &str = concat!(
    r#"<!DOCTYPE html><html><body><div id="outer" acacia-on="click" acacia-on-capture="click">"#,
    r#"<div id="middle" acacia-on="click"><div id="inner"></div></div></div></body></html>"#,
);

const OUTER: usize = 0;
const MIDDLE: usize = 1;
const INNER: usize = 2;

/// A world with one canvas mounted on `PATH` and the listeners' shared records.
struct Fixture {
    world: World,
    nodes: [u32; 3],
    calls: Calls,
    drops: Drops,
}

fn fixture() -> Fixture {
    let mut world = World::new();
    let state = mounted(PATH);
    let nodes = ["outer", "middle", "inner"].map(|id| {
        state
            .dom()
            .nodes
            .iter()
            .position(|node| node.id.as_deref() == Some(id))
            .unwrap() as u32
    });
    let mut store = crate::UIDocumentStore::new();
    store.insert(canvas_entity(), state);
    world.insert_resource(store);
    world.insert_resource(EngineEventQueue::new());
    Fixture {
        world,
        nodes,
        calls: Calls::default(),
        drops: Drops::default(),
    }
}

impl Fixture {
    fn recorder(&self, index: usize) -> Recorder {
        Recorder {
            calls: Arc::clone(&self.calls),
            _release: Release(Arc::clone(&self.drops)),
            ..Recorder::new(index)
        }
    }

    fn element(&self, node: usize) -> acacia_ui_api::UIElementId {
        let store = self.world.resource::<crate::UIDocumentStore>();
        store.get(canvas_entity()).unwrap().identify(self.nodes[node])
    }

    fn listen(&mut self, node: usize, options: (bool, bool, bool), recorder: Recorder) -> UIListenerId {
        let element = self.element(node);
        listen_on(&mut self.world, element, options, recorder)
    }

    fn owns(&self, node: usize, listener: UIListenerId) -> bool {
        self.world
            .resource::<crate::UIDocumentStore>()
            .owns_listener(canvas_entity(), self.element(node), listener)
    }

    fn called(&self) -> Vec<usize> {
        self.calls.lock().unwrap().iter().map(|call| call.0).collect()
    }

    fn released(&self) -> usize {
        self.drops.load(Ordering::SeqCst)
    }
}

/// Register a click listener on `element`, with `(capture, passive, once)`.
fn listen_on(
    world: &mut World,
    element: acacia_ui_api::UIElementId,
    (capture, passive, once): (bool, bool, bool),
    recorder: Recorder,
) -> UIListenerId {
    let store = world.resource_mut::<crate::UIDocumentStore>();
    let canvas = crate::presentation::element_owner(store, element).unwrap();
    store
        .get_mut(canvas)
        .unwrap()
        .add_event_listener(
            element,
            UIEventId::Click,
            UIEventPhase::End,
            UIListenerOptions {
                capture: UIBool::new(capture),
                passive: UIBool::new(passive),
                once: UIBool::new(once),
            },
            recorder.build(),
        )
        .unwrap()
}

fn world(
    options: &[(usize, bool, bool, bool)],
    stop_index: Option<usize>,
    immediate_stop_index: Option<usize>,
) -> (Fixture, Vec<UIListenerId>) {
    let mut fixture = fixture();
    let ids = options
        .iter()
        .enumerate()
        .map(|(index, &(node, capture, passive, once))| {
            let recorder = Recorder {
                stop: stop_index == Some(index),
                immediate_stop: immediate_stop_index == Some(index),
                ..fixture.recorder(index)
            };
            fixture.listen(node, (capture, passive, once), recorder)
        })
        .collect();
    (fixture, ids)
}

fn dispatch(world: &mut World, node: u32) -> UIDispatchOutcome {
    let store = world.resource::<crate::UIDocumentStore>();
    let mut queue = world.resources().borrow_mut::<EngineEventQueue>().unwrap();
    let mut sink = crate::UIActionSink::new(&mut queue);
    assert!(sink.push_node(
        store.get(canvas_entity()).unwrap(),
        canvas_entity(),
        node,
        0,
        UIEventId::Click.at(UIEventPhase::End),
        UIActionModifiers::EMPTY,
        UIActionPayload::new(UIActionPayloadData::Pointer(facts(0.0, 0.0))),
    ));
    drop(queue);
    drop(store);
    crate::action_events::dispatch::dispatch_next(world).unwrap().2
}

fn remove(world: &mut World, element: acacia_ui_api::UIElementId, listener: UIListenerId) -> bool {
    world
        .resource_mut::<crate::UIDocumentStore>()
        .remove_event_listener(UICommandListenerId {
            command: UICommandId::new(1),
            element,
            listener,
        })
        .unwrap()
}

fn replace(world: &mut World, document: &crate::CompiledUIDocument) -> bool {
    let store = world.resource_mut::<crate::UIDocumentStore>();
    crate::systems::replace_canvas_state_document(store.get_mut(canvas_entity()).unwrap(), document)
}

fn changed_document() -> crate::CompiledUIDocument {
    crate::test_support::document(r#"<!DOCTYPE html><html><body><div id="replaced"></div></body></html>"#)
}

#[test]
fn code_and_record_listeners_share_the_path_and_once_is_consumed() {
    use UIDispatchPhase::{Bubble, Capture, Target};
    let (mut fixture, ids) = world(
        &[
            (OUTER, true, true, true),
            (MIDDLE, true, true, false),
            (INNER, true, false, false),
            (INNER, false, true, false),
            (OUTER, false, true, false),
        ],
        None,
        None,
    );
    let inner = fixture.nodes[INNER];
    assert!(dispatch(&mut fixture.world, inner).default_prevented);
    assert_eq!(
        *fixture.calls.lock().unwrap(),
        [
            (0, Capture, false),
            (1, Capture, false),
            (2, Target, false),
            (3, Target, true),
            (4, Bubble, true),
        ]
    );
    let records: Vec<_> = fixture
        .world
        .resource::<EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .map(|record| record.event.dispatch_phase)
        .collect();
    assert_eq!(records, [Capture, Target, Bubble, Bubble]);
    assert_eq!(fixture.released(), 1, "the once listener is released after its call");

    fixture.calls.lock().unwrap().clear();
    dispatch(&mut fixture.world, inner);
    assert_eq!(fixture.called(), [1, 2, 3, 4]);

    let outer = fixture.element(OUTER);
    assert!(
        !remove(&mut fixture.world, outer, ids[0]),
        "the consumed id names nothing"
    );
    let fresh = fixture.listen(OUTER, (false, true, false), fixture.recorder(5));
    assert!(
        fresh.value() != 0 && !ids.contains(&fresh),
        "an id is never handed out twice"
    );
}

#[test]
fn a_stop_finishes_the_node_and_an_immediate_stop_skips_its_later_listeners() {
    for (stop_index, immediate_stop_index, expected) in [(Some(0), None, &[0, 1][..]), (None, Some(0), &[0][..])] {
        let (mut fixture, _) = world(
            &[
                (MIDDLE, true, true, false),
                (MIDDLE, true, true, false),
                (INNER, false, true, false),
            ],
            stop_index,
            immediate_stop_index,
        );
        let inner = fixture.nodes[INNER];
        let outcome = dispatch(&mut fixture.world, inner);
        assert!(outcome.propagation_stopped);
        assert!(!outcome.default_prevented);
        assert_eq!(fixture.called(), expected);
        assert_eq!(
            fixture
                .world
                .resource::<EngineEventQueue>()
                .current_frame_ui_actions()
                .len(),
            1
        );
    }
}

#[test]
fn a_listener_id_names_one_slot_on_one_element_and_removing_it_releases_the_callback() {
    let mut fixture = fixture();
    let first = fixture.listen(OUTER, (false, false, false), fixture.recorder(0));
    let (outer, middle) = (fixture.element(OUTER), fixture.element(MIDDLE));
    assert_ne!(first.value(), 0);
    {
        let store = fixture.world.resource::<crate::UIDocumentStore>();
        assert!(store.owns_listener(canvas_entity(), outer, first));
        assert!(!store.owns_listener(canvas_entity(), middle, first));
        assert!(!store.owns_listener(other_entity(), outer, first));
    }

    assert!(
        !remove(&mut fixture.world, middle, first),
        "the wrong element removes nothing"
    );
    assert_eq!(fixture.released(), 0);
    assert!(remove(&mut fixture.world, outer, first));
    assert_eq!(fixture.released(), 1);
    assert!(!remove(&mut fixture.world, outer, first), "a removed id names nothing");

    let second = fixture.listen(OUTER, (false, false, false), fixture.recorder(1));
    assert_ne!(first, second);
    assert_eq!(fixture.released(), 1);
}

#[test]
fn unmounting_a_canvas_releases_its_listeners_once() {
    let mut fixture = fixture();
    let listener = fixture.listen(OUTER, (false, false, false), fixture.recorder(0));
    fixture.listen(INNER, (true, true, false), fixture.recorder(1));
    let outer = fixture.element(OUTER);

    // The canvas has no `UICanvas`, so the sync unmounts it.
    crate::systems::canvas_sync::ui_canvas_sync_system(&mut fixture.world);
    crate::systems::canvas_sync::ui_canvas_sync_system(&mut fixture.world);

    assert_eq!(fixture.released(), 2);
    let store = fixture.world.resource::<crate::UIDocumentStore>();
    assert!(!store.owns_listener(canvas_entity(), outer, listener));
}

#[test]
fn replacing_a_document_releases_its_listeners_once() {
    let mut fixture = fixture();
    let listener = fixture.listen(OUTER, (false, false, false), fixture.recorder(0));
    fixture.listen(INNER, (true, true, false), fixture.recorder(1));
    let initial = {
        let store = fixture.world.resource::<crate::UIDocumentStore>();
        store.get(canvas_entity()).unwrap().document.as_ref().clone()
    };

    assert!(
        !replace(&mut fixture.world, &initial),
        "the same document keeps the instance"
    );
    assert_eq!(fixture.released(), 0);
    assert!(fixture.owns(OUTER, listener));

    let outer = fixture.element(OUTER);
    assert!(replace(&mut fixture.world, &changed_document()));
    assert_eq!(fixture.released(), 2);
    let store = fixture.world.resource::<crate::UIDocumentStore>();
    assert!(!store.owns_listener(canvas_entity(), outer, listener));
}

#[test]
fn a_listener_on_a_replacement_document_hears_its_events() {
    let mut fixture = fixture();
    let replacement =
        crate::test_support::document(&PATH.replace(r#"<div id="inner">"#, r#"<div id="inner" class="new">"#));
    assert!(replace(&mut fixture.world, &replacement));

    fixture.listen(INNER, (false, false, false), fixture.recorder(0));
    dispatch(&mut fixture.world, fixture.nodes[INNER]);

    assert_eq!(fixture.called(), [0]);
}

#[test]
fn a_dropped_instance_or_world_releases_its_listeners_once() {
    let listening = |world: &mut World, canvas: Entity| {
        world
            .resource_mut::<crate::UIDocumentStore>()
            .insert(canvas, mounted(PATH));
        let element = world
            .resource::<crate::UIDocumentStore>()
            .get(canvas)
            .unwrap()
            .element_handle("outer")
            .unwrap();
        let drops = Drops::default();
        let recorder = Recorder {
            _release: Release(Arc::clone(&drops)),
            ..Recorder::new(0)
        };
        listen_on(world, element, (false, false, false), recorder);
        drops
    };
    let released = |drops: &Drops| drops.load(Ordering::SeqCst);
    let mut world = World::new();
    world.insert_resource(crate::UIDocumentStore::new());

    let unwound = listening(&mut world, Entity::new(10, 1));
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _instance = world
            .resource_mut::<crate::UIDocumentStore>()
            .remove(Entity::new(10, 1));
        panic!("the instance is dropped by this unwind");
    }));
    assert!(panicked.is_err());
    assert_eq!(released(&unwound), 1);

    let replaced = listening(&mut world, Entity::new(11, 1));
    world
        .resource_mut::<crate::UIDocumentStore>()
        .insert(Entity::new(11, 1), mounted(PATH));
    assert_eq!(
        released(&replaced),
        1,
        "a second mount of the canvas replaces the first"
    );

    let discarded = listening(&mut world, Entity::new(12, 1));
    world
        .resource_mut::<crate::UIDocumentStore>()
        .retain(|canvas| *canvas != Entity::new(12, 1));
    assert_eq!(released(&discarded), 1);

    let dropped = listening(&mut world, Entity::new(13, 1));
    drop(world);
    assert_eq!(released(&dropped), 1);
    for drops in [unwound, replaced, discarded] {
        assert_eq!(released(&drops), 1, "nothing is released twice");
    }
}

#[test]
fn removing_an_owners_listeners_keeps_every_other_listener() {
    let mut fixture = fixture();
    let owned = |fixture: &Fixture, index, owner, instance| Recorder {
        owner,
        instance,
        ..fixture.recorder(index)
    };
    let quiet = (false, false, false);
    let engine = fixture.listen(OUTER, quiet, owned(&fixture, 0, UIListenerHostKind::Engine, None));
    let managed = fixture.listen(OUTER, quiet, owned(&fixture, 1, UIListenerHostKind::Managed, None));
    let first_script = fixture.listen(MIDDLE, quiet, owned(&fixture, 2, UIListenerHostKind::Rust, Some(7)));
    let second_script = fixture.listen(INNER, quiet, owned(&fixture, 3, UIListenerHostKind::Rust, Some(8)));
    let click = UIEventId::Click.at(UIEventPhase::End);

    let store = fixture.world.resource_mut::<crate::UIDocumentStore>();
    store.remove_listeners_of(UIListenerHostKind::Rust, Some(7));
    assert_eq!(fixture.released(), 1);
    assert!(!fixture.owns(MIDDLE, first_script));
    assert!(fixture.owns(INNER, second_script));

    let store = fixture.world.resource_mut::<crate::UIDocumentStore>();
    store.remove_listeners_of(UIListenerHostKind::Managed, None);
    assert_eq!(fixture.released(), 2);
    assert!(!fixture.owns(OUTER, managed));
    assert!(fixture.owns(OUTER, engine));

    let store = fixture.world.resource_mut::<crate::UIDocumentStore>();
    store.remove_listeners_of(UIListenerHostKind::Rust, None);
    store.remove_listeners_of(UIListenerHostKind::Engine, None);
    assert_eq!(fixture.released(), 4);
    let store = fixture.world.resource::<crate::UIDocumentStore>();
    let state = store.get(canvas_entity()).unwrap();
    assert!(
        !crate::action_events::has_listener(state, fixture.nodes[INNER], click),
        "no listener is left to hear the click"
    );
}

#[test]
fn a_listener_removed_by_an_earlier_one_is_not_called() {
    let mut fixture = fixture();
    let middle = fixture.element(MIDDLE);
    let later = Arc::new(Mutex::new(None));
    let remover = {
        let later = Arc::clone(&later);
        Recorder {
            act: Some(Box::new(move |world: &mut World| {
                let listener = later.lock().unwrap().expect("the later listener is registered");
                assert!(remove(world, middle, listener));
            })),
            ..fixture.recorder(0)
        }
    };
    fixture.listen(MIDDLE, (false, true, false), remover);
    let removed = fixture.listen(MIDDLE, (false, true, false), fixture.recorder(1));
    *later.lock().unwrap() = Some(removed);
    fixture.listen(OUTER, (false, true, false), fixture.recorder(2));

    let inner = fixture.nodes[INNER];
    dispatch(&mut fixture.world, inner);

    assert_eq!(fixture.called(), [0, 2]);
    assert_eq!(fixture.released(), 1);
}

#[test]
fn a_listener_that_removes_itself_finishes_before_its_callback_is_released() {
    let mut fixture = fixture();
    let middle = fixture.element(MIDDLE);
    let own = Arc::new(Mutex::new(None));
    let released_during_call = Arc::new(Mutex::new(None));
    let listener = {
        let own = Arc::clone(&own);
        let drops = Arc::clone(&fixture.drops);
        let released_during_call = Arc::clone(&released_during_call);
        Recorder {
            act: Some(Box::new(move |world: &mut World| {
                let listener = own.lock().unwrap().expect("the listener is registered");
                assert!(remove(world, middle, listener));
                *released_during_call.lock().unwrap() = Some(drops.load(Ordering::SeqCst));
            })),
            ..fixture.recorder(0)
        }
    };
    let id = fixture.listen(MIDDLE, (false, true, false), listener);
    *own.lock().unwrap() = Some(id);

    let inner = fixture.nodes[INNER];
    dispatch(&mut fixture.world, inner);

    assert_eq!(fixture.called(), [0]);
    assert_eq!(*released_during_call.lock().unwrap(), Some(0));
    assert_eq!(fixture.released(), 1);
    assert!(!fixture.owns(MIDDLE, id));
}

#[test]
fn a_listener_added_during_dispatch_runs_only_on_a_later_node() {
    let mut fixture = fixture();
    let (outer, middle) = (fixture.element(OUTER), fixture.element(MIDDLE));
    let adder = {
        let (calls, drops) = (Arc::clone(&fixture.calls), Arc::clone(&fixture.drops));
        Recorder {
            act: Some(Box::new(move |world: &mut World| {
                let recorder = |index| Recorder {
                    calls: Arc::clone(&calls),
                    _release: Release(Arc::clone(&drops)),
                    ..Recorder::new(index)
                };
                listen_on(world, middle, (false, true, false), recorder(1));
                listen_on(world, outer, (false, true, true), recorder(2));
            })),
            ..fixture.recorder(0)
        }
    };
    fixture.listen(MIDDLE, (false, true, true), adder);

    let inner = fixture.nodes[INNER];
    dispatch(&mut fixture.world, inner);
    assert_eq!(fixture.called(), [0, 2], "the listener added to the current node waits");

    fixture.calls.lock().unwrap().clear();
    dispatch(&mut fixture.world, inner);
    assert_eq!(fixture.called(), [1]);
}

#[test]
fn replacing_the_document_from_a_listener_ends_the_dispatch() {
    let mut fixture = fixture();
    let replacer = Recorder {
        act: Some(Box::new(|world: &mut World| {
            assert!(replace(world, &changed_document()));
        })),
        ..fixture.recorder(0)
    };
    fixture.listen(MIDDLE, (false, true, false), replacer);
    fixture.listen(MIDDLE, (false, true, false), fixture.recorder(1));
    fixture.listen(OUTER, (false, true, false), fixture.recorder(2));

    let inner = fixture.nodes[INNER];
    dispatch(&mut fixture.world, inner);

    assert_eq!(fixture.called(), [0]);
    assert_eq!(
        fixture.released(),
        3,
        "the running listener is released once its call returns"
    );
}
