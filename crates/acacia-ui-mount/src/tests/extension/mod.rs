//! What a package gets, and what it may do with it.
//!
//! The contract is exercised with a package this crate owns: a fixture that
//! claims one tag, records every callback it is given, and attaches or detaches
//! a dynamic image source on demand. Nothing here decodes anything -- what is
//! pinned is the lifecycle (who is handed to whom, and when), the refusals, and
//! that a source never outlives the element it belongs to.

use std::sync::{Arc, Mutex};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_core::{CompiledUiDocument, DomTree};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{UiDynamicImageSources, UiDynamicSourceFormat, UiDynamicSourceId};

use crate::extension::{
    UiExtensionAttachments, UiExtensionElement, UiExtensionElements, UiExtensionFrame,
    UiExtensionRefusal, UiMountedExtension, UiMountedExtensions, ui_extension_system,
};
use crate::mounted::{MountedUiInstance, UiDocumentStore, UiHandleRefusal};

include!("elements.rs");

/// The runtime key the fixture package publishes.
const FIXTURE_KEY: &str = "acacia-ui-fixture.ui";
/// The tag the fixture package owns.
const FIXTURE_TAG: &str = "surface";
/// The values the fixture package published, and may therefore write.
const FIXTURE_VALUES: &[&str] = &["src", "loop"];

/// One thing the fixture package was asked to do.
#[derive(Clone, Debug, PartialEq)]
enum Call {
    Mount(UiExtensionElement),
    Update(Vec<UiExtensionElement>),
    Unmount(UiExtensionElement),
}

/// What the fixture does to each of its elements when it updates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Action {
    #[default]
    Nothing,
    Attach,
    Detach,
}

#[derive(Debug, Default)]
struct Log {
    calls: Vec<Call>,
    refusals: Vec<UiExtensionRefusal>,
}

/// A package that does nothing but remember what it was asked.
struct Fixture {
    key: &'static str,
    tags: &'static [&'static str],
    log: Arc<Mutex<Log>>,
    action: Arc<Mutex<Action>>,
}

impl UiMountedExtension for Fixture {
    fn key(&self) -> &'static str {
        self.key
    }

    fn elements(&self) -> &'static [&'static str] {
        self.tags
    }

    fn values(&self) -> &'static [&'static str] {
        FIXTURE_VALUES
    }

    fn on_mount(&self, frame: &mut UiExtensionFrame<'_>, element: UiExtensionElement) {
        let _ = frame;
        self.record(Call::Mount(element));
    }

    fn update(&self, frame: &mut UiExtensionFrame<'_>) {
        let live: Vec<UiExtensionElement> = frame.elements.iter().collect();
        self.record(Call::Update(live.clone()));
        let action = *self.action.lock().expect("the fixture action is readable");
        for element in live {
            let outcome = match action {
                Action::Nothing => continue,
                Action::Attach => frame
                    .elements
                    .attach_dynamic_image(element, UiDynamicSourceFormat::Rgba8)
                    .map(|_| ()),
                Action::Detach => frame.elements.detach_dynamic_image(element).map(|_| ()),
            };
            if let Err(refusal) = outcome {
                self.log
                    .lock()
                    .expect("the fixture log is writable")
                    .refusals
                    .push(refusal);
            }
        }
    }

    fn on_unmount(&self, frame: &mut UiExtensionFrame<'_>, element: UiExtensionElement) {
        // A departing element's handle no longer resolves, which is the whole
        // point of retiring it: reads through it are refused rather than
        // addressing whatever now sits at that index.
        if let Ok(value) = frame.elements.value(element, "src") {
            let _ = value;
        }
        self.record(Call::Unmount(element));
    }
}

impl Fixture {
    fn record(&self, call: Call) {
        self.log
            .lock()
            .expect("the fixture log is writable")
            .calls
            .push(call);
    }
}

/// A document whose `<body>` holds `tags` in order. A tag starting with `#` is
/// a text run, so a test can pin that text nodes are never claimed.
fn built(tags: &[&str]) -> Arc<CompiledUiDocument> {
    let mut dom = DomTree::new();
    let root = dom.root;
    let body = dom.add_node(root, "body");
    for tag in tags {
        match tag.strip_prefix('#') {
            Some(text) => dom.add_text(body, text),
            None => dom.add_node(body, tag),
        };
    }
    Arc::new(crate::test_support::from_dom(dom, Vec::new()))
}

/// A world with the fixture package installed and nothing mounted.
struct Harness {
    world: World,
    log: Arc<Mutex<Log>>,
    action: Arc<Mutex<Action>>,
}

impl Harness {
    fn new() -> Self {
        let mut world = World::new();
        world.insert_resource(UiDocumentStore::new());
        let log = Arc::new(Mutex::new(Log::default()));
        let action = Arc::new(Mutex::new(Action::Nothing));
        let mut extensions = UiMountedExtensions::new();
        extensions.register(Box::new(Fixture {
            key: FIXTURE_KEY,
            tags: &[FIXTURE_TAG],
            log: Arc::clone(&log),
            action: Arc::clone(&action),
        }));
        world.insert_resource(extensions);
        Self { world, log, action }
    }

    /// Install a second package, claiming `tags` under `key`.
    fn install(&mut self, key: &'static str, tags: &'static [&'static str]) -> Arc<Mutex<Log>> {
        let log = Arc::new(Mutex::new(Log::default()));
        let mut extensions = self
            .world
            .remove_resource::<UiMountedExtensions>()
            .expect("the harness installs the extensions");
        extensions.register(Box::new(Fixture {
            key,
            tags,
            log: Arc::clone(&log),
            action: Arc::new(Mutex::new(Action::Nothing)),
        }));
        self.world.insert_resource(extensions);
        log
    }

    fn mount(&mut self, tags: &[&str]) -> Entity {
        let canvas = self.world.spawn();
        self.remount(canvas, tags);
        canvas
    }

    /// Replace what `canvas` mounted, the way a document reload does: the slot
    /// range is kept and the generation moves on.
    fn remount(&mut self, canvas: Entity, tags: &[&str]) {
        let mut instance = MountedUiInstance::new(built(tags), None);
        let store = self.store_mut();
        if let Some(previous) = store.get(canvas) {
            instance.adopt_identity_of(previous);
        }
        store.insert(canvas, instance);
    }

    fn unmount(&mut self, canvas: Entity) {
        self.store_mut().remove(canvas);
    }

    fn store_mut(&mut self) -> &mut UiDocumentStore {
        self.world
            .get_resource_mut::<UiDocumentStore>()
            .expect("the harness installs the store")
    }

    fn run(&mut self) {
        ui_extension_system(&mut self.world);
    }

    fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut self.log.lock().expect("the fixture log is readable").calls)
    }

    fn refusals(&self) -> Vec<UiExtensionRefusal> {
        self.log
            .lock()
            .expect("the fixture log is readable")
            .refusals
            .clone()
    }

    fn set_action(&self, action: Action) {
        *self.action.lock().expect("the fixture action is writable") = action;
    }

    fn source_count(&self) -> usize {
        self.world
            .get_resource::<UiDynamicImageSources>()
            .map_or(0, |sources| sources.len())
    }

    /// The dynamic source attached to one node of one canvas.
    fn attached(&self, canvas: Entity, node: u32) -> Option<UiDynamicSourceId> {
        self.world
            .get_resource::<UiDocumentStore>()
            .expect("the harness installs the store")
            .get(canvas)?
            .dynamic_image_at(node)
    }
}

/// The elements one `Call::Update` was given, as node indices.
fn updated(call: &Call) -> Vec<u32> {
    match call {
        Call::Update(live) => live.iter().map(|element| element.node).collect(),
        other => panic!("expected an update, got {other:?}"),
    }
}

#[test]
fn a_mount_hands_every_owned_element_to_its_package_once() {
    let mut harness = Harness::new();
    // html, body, then the authored children: 2 and 4 are the fixture's.
    let canvas = harness.mount(&[FIXTURE_TAG, "div", FIXTURE_TAG]);
    harness.run();

    let calls = harness.take_calls();
    assert_eq!(calls.len(), 3, "two mounts and one update, got {calls:?}");
    assert!(matches!(calls[0], Call::Mount(element) if element.node == 2));
    assert!(matches!(calls[1], Call::Mount(element) if element.node == 4));
    assert_eq!(updated(&calls[2]), vec![2, 4]);
    let Call::Mount(first) = calls[0] else {
        unreachable!("just asserted")
    };
    assert_eq!(first.canvas, canvas);
}

#[test]
fn an_unclaimed_tag_and_a_text_run_are_never_handed_over() {
    let mut harness = Harness::new();
    harness.mount(&["div", "#hello", "span"]);
    harness.run();

    let calls = harness.take_calls();
    assert_eq!(calls.len(), 1, "only the update runs, got {calls:?}");
    assert_eq!(updated(&calls[0]), Vec::<u32>::new());
}

#[test]
fn a_mount_that_did_not_change_is_not_attached_again() {
    let mut harness = Harness::new();
    harness.mount(&[FIXTURE_TAG]);
    harness.run();
    assert_eq!(harness.take_calls().len(), 2);

    harness.run();
    harness.run();
    let calls = harness.take_calls();
    assert_eq!(calls.len(), 2, "a steady mount only updates, got {calls:?}");
    assert_eq!(updated(&calls[0]), vec![2]);
    assert_eq!(updated(&calls[1]), vec![2]);
}

#[test]
fn unmounting_a_canvas_retires_the_elements_it_held() {
    let mut harness = Harness::new();
    let canvas = harness.mount(&[FIXTURE_TAG, FIXTURE_TAG]);
    harness.run();
    let _ = harness.take_calls();

    harness.unmount(canvas);
    harness.run();

    let calls = harness.take_calls();
    assert_eq!(calls.len(), 3, "two unmounts and one update, got {calls:?}");
    assert!(matches!(calls[0], Call::Unmount(element) if element.node == 2));
    assert!(matches!(calls[1], Call::Unmount(element) if element.node == 3));
    assert_eq!(updated(&calls[2]), Vec::<u32>::new());
}

#[test]
fn during_an_unmount_the_departing_element_is_not_in_the_live_list() {
    let mut harness = Harness::new();
    let canvas = harness.mount(&[FIXTURE_TAG]);
    harness.run();
    let _ = harness.take_calls();

    harness.unmount(canvas);
    harness.run();

    // `on_unmount` read through the departing handle; it is refused, not
    // answered, because the mount that issued it is gone.
    let calls = harness.take_calls();
    assert!(matches!(calls[0], Call::Unmount(_)));
    assert_eq!(updated(&calls[1]), Vec::<u32>::new());
}

#[test]
fn a_remount_departs_the_old_elements_and_arrives_new_ones() {
    let mut harness = Harness::new();
    let canvas = harness.mount(&[FIXTURE_TAG]);
    harness.run();
    let before = match harness.take_calls().first() {
        Some(Call::Mount(element)) => *element,
        other => panic!("expected a mount, got {other:?}"),
    };

    harness.remount(canvas, &[FIXTURE_TAG]);
    harness.run();

    let calls = harness.take_calls();
    assert_eq!(
        calls.len(),
        3,
        "one unmount, one mount, one update: {calls:?}"
    );
    assert_eq!(calls[0], Call::Unmount(before));
    let Call::Mount(after) = calls[1] else {
        panic!("expected the new element, got {:?}", calls[1])
    };
    assert_eq!(after.node, before.node);
    assert_ne!(
        after.element, before.element,
        "a remount issues a different handle for the same node"
    );
}

#[test]
fn each_package_is_handed_only_the_elements_it_claims() {
    let mut harness = Harness::new();
    let other = harness.install("acacia-ui-fixture-other.ui", &["panel"]);
    harness.mount(&[FIXTURE_TAG, "panel", "div"]);
    harness.run();

    let mine = harness.take_calls();
    assert!(matches!(mine[0], Call::Mount(element) if element.node == 2));
    assert_eq!(updated(&mine[1]), vec![2]);

    let theirs = std::mem::take(&mut other.lock().expect("readable").calls);
    assert!(matches!(theirs[0], Call::Mount(element) if element.node == 3));
    assert_eq!(updated(&theirs[1]), vec![3]);
}

#[test]
fn registering_a_key_twice_keeps_one_package() {
    let mut extensions = UiMountedExtensions::new();
    let log = Arc::new(Mutex::new(Log::default()));
    for _ in 0..2 {
        extensions.register(Box::new(Fixture {
            key: FIXTURE_KEY,
            tags: &[FIXTURE_TAG],
            log: Arc::clone(&log),
            action: Arc::new(Mutex::new(Action::Nothing)),
        }));
    }
    assert_eq!(extensions.len(), 1);
    assert!(extensions.contains(FIXTURE_KEY));
    assert!(!extensions.contains("nobody.ui"));
}

#[test]
fn a_world_with_no_packages_leaves_the_mount_alone() {
    let mut world = World::new();
    let canvas = world.spawn();
    let mut store = UiDocumentStore::new();
    store.insert(canvas, MountedUiInstance::new(built(&[FIXTURE_TAG]), None));
    world.insert_resource(store);
    world.insert_resource(UiMountedExtensions::new());

    ui_extension_system(&mut world);

    assert!(world.get_resource::<UiDocumentStore>().is_some());
    assert!(world.get_resource::<UiExtensionAttachments>().is_none());
}

#[test]
fn attaching_a_source_registers_it_and_repaints_the_element() {
    let mut harness = Harness::new();
    harness.set_action(Action::Attach);
    let canvas = harness.mount(&[FIXTURE_TAG]);
    harness.run();

    assert_eq!(harness.source_count(), 1);
    let id = harness
        .attached(canvas, 2)
        .expect("the element presents one");
    let store = harness
        .world
        .get_resource::<UiDocumentStore>()
        .expect("installed");
    let instance = store.get(canvas).expect("mounted");
    assert_eq!(id.element, instance.identify(2));
    assert_eq!(id.window, instance.target_window);
    assert!(instance.nodes[2].dirty.intersects(DirtyFlags::PAINT_DIRTY));
}

#[test]
fn a_second_source_on_one_element_is_refused() {
    let mut harness = Harness::new();
    harness.set_action(Action::Attach);
    harness.mount(&[FIXTURE_TAG]);
    harness.run();
    assert!(harness.refusals().is_empty());

    // The second frame attaches again over the same element.
    harness.run();
    assert_eq!(
        harness.refusals(),
        vec![UiExtensionRefusal::AlreadyAttached]
    );
    assert_eq!(harness.source_count(), 1);
}

#[test]
fn detaching_gives_the_element_back_to_its_style() {
    let mut harness = Harness::new();
    harness.set_action(Action::Attach);
    let canvas = harness.mount(&[FIXTURE_TAG]);
    harness.run();
    assert_eq!(harness.source_count(), 1);

    harness.set_action(Action::Detach);
    harness.run();

    assert_eq!(harness.source_count(), 0);
    assert_eq!(harness.attached(canvas, 2), None);
    assert!(harness.refusals().is_empty());
}

#[test]
fn a_source_whose_element_unmounted_is_retired_even_if_its_package_forgot() {
    let mut harness = Harness::new();
    harness.set_action(Action::Attach);
    let canvas = harness.mount(&[FIXTURE_TAG]);
    harness.run();
    assert_eq!(harness.source_count(), 1);

    // The fixture never detaches; the driver retires the source because the
    // handle it is keyed by resolves nowhere any more.
    harness.set_action(Action::Nothing);
    harness.unmount(canvas);
    harness.run();

    assert_eq!(harness.source_count(), 0);
}

#[test]
fn a_remount_gives_the_same_node_a_different_source() {
    let mut harness = Harness::new();
    harness.set_action(Action::Attach);
    let canvas = harness.mount(&[FIXTURE_TAG]);
    harness.run();
    let before = harness.attached(canvas, 2).expect("attached");

    harness.remount(canvas, &[FIXTURE_TAG]);
    harness.run();
    let after = harness.attached(canvas, 2).expect("attached again");

    assert_ne!(before, after);
    assert_eq!(
        harness.source_count(),
        1,
        "the retired source went with the mount that issued it"
    );
}

#[test]
fn a_fresh_mount_with_the_same_generation_replaces_its_attachment_rows() {
    let mut harness = Harness::new();
    harness.set_action(Action::Attach);
    let canvas = harness.mount(&[FIXTURE_TAG]);
    harness.run();
    let before = harness.attached(canvas, 2).unwrap();
    let _ = harness.take_calls();
    // A fresh mount, including a document that outgrows the old slot range,
    // can restart at generation one while owning different slots.
    harness.store_mut().insert(
        canvas,
        MountedUiInstance::new(built(&["div", FIXTURE_TAG]), None),
    );
    harness.run();
    let after = harness.attached(canvas, 3).unwrap();
    assert_eq!(before.element.generation, after.element.generation);
    assert_ne!(before.element.slot, after.element.slot);
    assert_eq!(harness.source_count(), 1);
    let calls = harness.take_calls();
    assert!(matches!(calls[0], Call::Unmount(element) if element.element == before.element));
    assert!(matches!(calls[1], Call::Mount(element) if element.element == after.element));
    assert_eq!(updated(&calls[2]), vec![3]);
}
