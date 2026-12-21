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
    r#"<!DOCTYPE html><html><body><div id="outer">"#,
    r#"<div id="middle"><div id="inner"></div></div></div></body></html>"#,
);

const OUTER: usize = 0;
const MIDDLE: usize = 1;
const INNER: usize = 2;

/// A world with one canvas mounted on `PATH` and the listeners' shared records.
struct Fixture {
    world: World,
    canvas: Entity,
    nodes: [Entity; 3],
    calls: Calls,
    drops: Drops,
}

fn fixture() -> Fixture {
    let mut world = World::new();
    let canvas = world.spawn();
    let state = mounted(&mut world, canvas, PATH);
    let nodes = ["outer", "middle", "inner"].map(|id| state.find_authored_node(&world, id).unwrap());
    let mut store = crate::UIDocumentStore::new();
    store.insert(canvas, state);
    world.insert_resource(store);
    world.insert_resource(EngineEventQueue::new());
    Fixture {
        world,
        canvas,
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
        store.get(self.canvas).unwrap().identify(self.nodes[node])
    }

    fn listen(&mut self, node: usize, options: (bool, bool, bool), recorder: Recorder) -> UIListenerId {
        let element = self.element(node);
        listen_on(&mut self.world, element, options, recorder)
    }

    fn owns(&self, node: usize, listener: UIListenerId) -> bool {
        crate::UIDocumentStore::owns_listener(&self.world, self.canvas, self.element(node), listener)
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
    let canvas = {
        let store = world.resource::<crate::UIDocumentStore>();
        crate::presentation::element_owner(world, &store, element).unwrap()
    };
    crate::UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        state
            .add_event_listener(
                world,
                element,
                "click",
                UIListenerOptions {
                    capture: UIBool::new(capture),
                    passive: UIBool::new(passive),
                    once: UIBool::new(once),
                },
                recorder.build(),
            )
            .unwrap()
    })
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

fn dispatch(world: &mut World, canvas: Entity, node: Entity) -> UIDispatchOutcome {
    world
        .resource_scope::<EngineEventQueue, _>(|world, queue| {
            let store = world.resource::<crate::UIDocumentStore>();
            let mut sink = crate::UIActionSink::new(queue);
            assert!(sink.push_node(
                world,
                store.get(canvas).unwrap(),
                canvas,
                node,
                0,
                UIEventId::Click.at(UIEventPhase::End),
                UIActionModifiers::EMPTY,
                UIActionPayload::new(UIActionPayloadData::Pointer(facts(0.0, 0.0))),
            ));
        })
        .unwrap();
    crate::action_events::dispatch::dispatch_next(world).unwrap().2
}

fn remove(world: &mut World, element: acacia_ui_api::UIElementId, listener: UIListenerId) -> bool {
    crate::UIDocumentStore::remove_event_listener(
        world,
        UICommandListenerId {
            command: UICommandId::new(1),
            element,
            listener,
        },
    )
    .unwrap()
}

fn replace(world: &mut World, canvas: Entity, document: &crate::CompiledUIDocument) -> bool {
    crate::UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        crate::systems::replace_canvas_state_document(world, state, document)
    })
    .unwrap()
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
    assert!(dispatch(&mut fixture.world, fixture.canvas, inner).default_prevented);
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
    assert_eq!(records, [Target]);
    assert_eq!(fixture.released(), 1, "the once listener is released after its call");

    fixture.calls.lock().unwrap().clear();
    dispatch(&mut fixture.world, fixture.canvas, inner);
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
        let outcome = dispatch(&mut fixture.world, fixture.canvas, inner);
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
    let other = fixture.world.spawn();
    assert!(crate::UIDocumentStore::owns_listener(
        &fixture.world,
        fixture.canvas,
        outer,
        first
    ));
    assert!(!crate::UIDocumentStore::owns_listener(
        &fixture.world,
        fixture.canvas,
        middle,
        first
    ));
    assert!(!crate::UIDocumentStore::owns_listener(
        &fixture.world,
        other,
        outer,
        first
    ));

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
    assert!(!crate::UIDocumentStore::owns_listener(
        &fixture.world,
        fixture.canvas,
        outer,
        listener
    ));
}

#[test]
fn replacing_a_document_releases_its_listeners_once() {
    let mut fixture = fixture();
    let listener = fixture.listen(OUTER, (false, false, false), fixture.recorder(0));
    fixture.listen(INNER, (true, true, false), fixture.recorder(1));
    let initial = {
        let store = fixture.world.resource::<crate::UIDocumentStore>();
        store.get(fixture.canvas).unwrap().document.as_ref().clone()
    };

    assert!(
        !replace(&mut fixture.world, fixture.canvas, &initial),
        "the same document keeps the instance"
    );
    assert_eq!(fixture.released(), 0);
    assert!(fixture.owns(OUTER, listener));

    let outer = fixture.element(OUTER);
    assert!(replace(&mut fixture.world, fixture.canvas, &changed_document()));
    assert_eq!(fixture.released(), 2);
    assert!(!crate::UIDocumentStore::owns_listener(
        &fixture.world,
        fixture.canvas,
        outer,
        listener
    ));
}

#[test]
fn a_listener_on_a_replacement_document_hears_its_events() {
    let mut fixture = fixture();
    let replacement =
        crate::test_support::document(&PATH.replace(r#"<div id="inner">"#, r#"<div id="inner" class="new">"#));
    assert!(replace(&mut fixture.world, fixture.canvas, &replacement));
    let inner = fixture
        .world
        .resource::<crate::UIDocumentStore>()
        .get(fixture.canvas)
        .unwrap()
        .find_authored_node(&fixture.world, "inner")
        .unwrap();
    fixture.nodes[INNER] = inner;

    fixture.listen(INNER, (false, false, false), fixture.recorder(0));
    dispatch(&mut fixture.world, fixture.canvas, inner);

    assert_eq!(fixture.called(), [0]);
}

#[test]
fn a_dropped_instance_or_world_releases_its_listeners_once() {
    let listening = |world: &mut World, canvas: Entity| {
        let state = mounted(world, canvas, PATH);
        let element = state.element_handle(world, "outer").unwrap();
        crate::UIDocumentStore::mount(world, canvas, state);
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

    let c10 = world.spawn();
    let unwound = listening(&mut world, c10);
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert!(crate::UIDocumentStore::unmount(&mut world, c10));
        panic!("the instance is unmounted before this unwind");
    }));
    assert!(panicked.is_err());
    assert_eq!(released(&unwound), 1);

    let c11 = world.spawn();
    let replaced = listening(&mut world, c11);
    let next = mounted(&mut world, c11, PATH);
    crate::UIDocumentStore::mount(&mut world, c11, next);
    assert_eq!(
        released(&replaced),
        1,
        "a second mount of the canvas replaces the first"
    );

    let c12 = world.spawn();
    let discarded = listening(&mut world, c12);
    crate::UIDocumentStore::retain_live(&mut world, |canvas| canvas != c12);
    assert_eq!(released(&discarded), 1);

    let c13 = world.spawn();
    let dropped = listening(&mut world, c13);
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

    crate::UIDocumentStore::remove_listeners_of(&mut fixture.world, UIListenerHostKind::Rust, Some(7));
    assert_eq!(fixture.released(), 1);
    assert!(!fixture.owns(MIDDLE, first_script));
    assert!(fixture.owns(INNER, second_script));

    crate::UIDocumentStore::remove_listeners_of(&mut fixture.world, UIListenerHostKind::Managed, None);
    assert_eq!(fixture.released(), 2);
    assert!(!fixture.owns(OUTER, managed));
    assert!(fixture.owns(OUTER, engine));

    crate::UIDocumentStore::remove_listeners_of(&mut fixture.world, UIListenerHostKind::Rust, None);
    crate::UIDocumentStore::remove_listeners_of(&mut fixture.world, UIListenerHostKind::Engine, None);
    assert_eq!(fixture.released(), 4);
    let store = fixture.world.resource::<crate::UIDocumentStore>();
    let state = store.get(fixture.canvas).unwrap();
    assert!(
        !crate::action_events::has_listener(&fixture.world, state, fixture.nodes[INNER], click),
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
    dispatch(&mut fixture.world, fixture.canvas, inner);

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
    dispatch(&mut fixture.world, fixture.canvas, inner);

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
    dispatch(&mut fixture.world, fixture.canvas, inner);
    assert_eq!(fixture.called(), [0, 2], "the listener added to the current node waits");

    fixture.calls.lock().unwrap().clear();
    dispatch(&mut fixture.world, fixture.canvas, inner);
    assert_eq!(fixture.called(), [1]);
}

#[test]
fn replacing_the_document_from_a_listener_ends_the_dispatch() {
    let mut fixture = fixture();
    let canvas = fixture.canvas;
    let replacer = Recorder {
        act: Some(Box::new(move |world: &mut World| {
            assert!(replace(world, canvas, &changed_document()));
        })),
        ..fixture.recorder(0)
    };
    fixture.listen(MIDDLE, (false, true, false), replacer);
    fixture.listen(MIDDLE, (false, true, false), fixture.recorder(1));
    fixture.listen(OUTER, (false, true, false), fixture.recorder(2));

    let inner = fixture.nodes[INNER];
    dispatch(&mut fixture.world, fixture.canvas, inner);

    assert_eq!(fixture.called(), [0]);
    assert_eq!(
        fixture.released(),
        3,
        "the running listener is released once its call returns"
    );
}
