//! What a package gets, and what it may do with it.
//!
//! The contract is exercised with a package this crate owns: a fixture that
//! claims one tag, records every callback it is given, and attaches or detaches
//! a dynamic image source on demand. Nothing here decodes anything -- what is
//! pinned is the lifecycle (who is handed to whom, and when), the refusals, and
//! that a source never outlives the element it belongs to.

use acacia_core::engine::EntityBits;
use std::sync::{Arc, Mutex};

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_node::NodeAsset;
use acacia_ui_core::DomTree;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_paint::{UIDynamicImageSources, UIDynamicSourceFormat, UIDynamicSourceId};

use crate::extension::{
    UIExtensionAttachments, UIExtensionElement, UIExtensionElements, UIExtensionFrame, UIExtensionRefusal,
    UIMountedExtension, UIMountedExtensions, ui_extension_system,
};
use crate::mounted::{MountedUIInstance, UIDocumentStore, UIHandleRefusal};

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
    Mount(UIExtensionElement),
    Update(Vec<UIExtensionElement>),
    Unmount(UIExtensionElement),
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
    refusals: Vec<UIExtensionRefusal>,
}

/// A package that does nothing but remember what it was asked.
struct Fixture {
    key: &'static str,
    tags: &'static [&'static str],
    log: Arc<Mutex<Log>>,
    action: Arc<Mutex<Action>>,
}

impl UIMountedExtension for Fixture {
    fn key(&self) -> &'static str {
        self.key
    }

    fn elements(&self) -> &'static [&'static str] {
        self.tags
    }

    fn values(&self) -> &'static [&'static str] {
        FIXTURE_VALUES
    }

    fn on_mount(&self, frame: &mut UIExtensionFrame<'_>, element: UIExtensionElement) {
        let _ = frame;
        self.record(Call::Mount(element));
    }

    fn update(&self, frame: &mut UIExtensionFrame<'_>) {
        let live: Vec<UIExtensionElement> = frame.elements.iter().collect();
        self.record(Call::Update(live.clone()));
        let action = *self.action.lock().expect("the fixture action is readable");
        for element in live {
            let outcome = match action {
                Action::Nothing => continue,
                Action::Attach => frame
                    .elements
                    .attach_dynamic_image(frame.world, element, UIDynamicSourceFormat::Rgba8)
                    .map(|_| ()),
                Action::Detach => frame.elements.detach_dynamic_image(frame.world, element).map(|_| ()),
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

    fn on_unmount(&self, frame: &mut UIExtensionFrame<'_>, element: UIExtensionElement) {
        // A departing element's handle no longer resolves, which is the whole
        // point of retiring it: reads through it are refused rather than
        // addressing whatever now sits at that index.
        if let Ok(value) = frame.elements.value(frame.world, element, "src") {
            let _ = value;
        }
        self.record(Call::Unmount(element));
    }
}

impl Fixture {
    fn record(&self, call: Call) {
        self.log.lock().expect("the fixture log is writable").calls.push(call);
    }
}

/// A document whose `<body>` holds `tags` in order. A tag starting with `#` is
/// a text run, so a test can pin that text nodes are never claimed.
fn built(tags: &[&str]) -> Arc<NodeAsset> {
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
        world.insert_resource(UIDocumentStore::new());
        let log = Arc::new(Mutex::new(Log::default()));
        let action = Arc::new(Mutex::new(Action::Nothing));
        let mut extensions = UIMountedExtensions::new();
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
            .remove_resource::<UIMountedExtensions>()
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

    /// Replace what `canvas` mounted, the way a document reload does: the
    /// previous ECS subtree is despawned and the generation moves on.
    fn remount(&mut self, canvas: Entity, tags: &[&str]) {
        let prev_gen = self
            .world
            .get_resource::<UIDocumentStore>()
            .and_then(|store| store.get(canvas).map(MountedUIInstance::generation));
        UIDocumentStore::unmount(&mut self.world, canvas);
        let mut instance = MountedUIInstance::mount(&mut self.world, canvas, built(tags), None);
        if let Some(generation) = prev_gen {
            instance.generation = generation + 1;
        }
        UIDocumentStore::mount(&mut self.world, canvas, instance);
    }

    fn unmount(&mut self, canvas: Entity) {
        UIDocumentStore::unmount(&mut self.world, canvas);
    }

    fn run(&mut self) {
        ui_extension_system(&mut self.world);
    }

    fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut self.log.lock().expect("the fixture log is readable").calls)
    }

    fn refusals(&self) -> Vec<UIExtensionRefusal> {
        self.log.lock().expect("the fixture log is readable").refusals.clone()
    }

    fn set_action(&self, action: Action) {
        *self.action.lock().expect("the fixture action is writable") = action;
    }

    fn source_count(&self) -> usize {
        self.world
            .get_resource::<UIDynamicImageSources>()
            .map_or(0, |sources| sources.len())
    }

    /// Mounted element entities of `canvas` carrying `tag`, in tree order.
    fn nodes_with_tag(&self, canvas: Entity, tag: &str) -> Vec<Entity> {
        let store = self
            .world
            .get_resource::<UIDocumentStore>()
            .expect("the harness installs the store");
        let Some(instance) = store.get(canvas) else {
            return Vec::new();
        };
        let views = crate::ecs_dom::UIWorldViews::new(&self.world);
        let tree = views.tree(instance);
        tree.pre_order().filter(|&node| tree.tag(node) == tag).collect()
    }

    /// The dynamic source attached to one node of one canvas.
    fn attached(&self, canvas: Entity, node: Entity) -> Option<UIDynamicSourceId> {
        self.world
            .get_resource::<UIDocumentStore>()
            .expect("the harness installs the store")
            .get(canvas)?
            .dynamic_image_at(&self.world, node)
    }
}

/// The elements one `Call::Update` was given, as entities.
fn updated(call: &Call) -> Vec<Entity> {
    match call {
        Call::Update(live) => live.iter().map(|element| element.node).collect(),
        other => panic!("expected an update, got {other:?}"),
    }
}

#[test]
fn a_mount_hands_every_owned_element_to_its_package_once() {
    let mut harness = Harness::new();
    let canvas = harness.mount(&[FIXTURE_TAG, "div", FIXTURE_TAG]);
    let surfaces = harness.nodes_with_tag(canvas, FIXTURE_TAG);
    assert_eq!(surfaces.len(), 2);
    harness.run();

    let calls = harness.take_calls();
    assert_eq!(calls.len(), 3, "two mounts and one update, got {calls:?}");
    assert!(matches!(calls[0], Call::Mount(element) if element.node == surfaces[0]));
    assert!(matches!(calls[1], Call::Mount(element) if element.node == surfaces[1]));
    assert_eq!(updated(&calls[2]), surfaces);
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
    assert_eq!(updated(&calls[0]), Vec::<Entity>::new());
}

#[test]
fn a_mount_that_did_not_change_is_not_attached_again() {
    let mut harness = Harness::new();
    let canvas = harness.mount(&[FIXTURE_TAG]);
    let surfaces = harness.nodes_with_tag(canvas, FIXTURE_TAG);
    harness.run();
    assert_eq!(harness.take_calls().len(), 2);

    harness.run();
    harness.run();
    let calls = harness.take_calls();
    assert_eq!(calls.len(), 2, "a steady mount only updates, got {calls:?}");
    assert_eq!(updated(&calls[0]), surfaces);
    assert_eq!(updated(&calls[1]), surfaces);
}

#[test]
fn unmounting_a_canvas_retires_the_elements_it_held() {
    let mut harness = Harness::new();
    let canvas = harness.mount(&[FIXTURE_TAG, FIXTURE_TAG]);
    let surfaces = harness.nodes_with_tag(canvas, FIXTURE_TAG);
    assert_eq!(surfaces.len(), 2);
    harness.run();
    let _ = harness.take_calls();

    harness.unmount(canvas);
    harness.run();

    let calls = harness.take_calls();
    assert_eq!(calls.len(), 3, "two unmounts and one update, got {calls:?}");
    assert!(matches!(calls[0], Call::Unmount(element) if element.node == surfaces[0]));
    assert!(matches!(calls[1], Call::Unmount(element) if element.node == surfaces[1]));
    assert_eq!(updated(&calls[2]), Vec::<Entity>::new());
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
    assert_eq!(updated(&calls[1]), Vec::<Entity>::new());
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
    assert_eq!(calls.len(), 3, "one unmount, one mount, one update: {calls:?}");
    assert_eq!(calls[0], Call::Unmount(before));
    let Call::Mount(after) = calls[1] else {
        panic!("expected the new element, got {:?}", calls[1])
    };
    assert_ne!(after.node, before.node);
    assert_ne!(
        after.element, before.element,
        "a remount issues a different handle for the remounted element"
    );
}

#[test]
fn each_package_is_handed_only_the_elements_it_claims() {
    let mut harness = Harness::new();
    let other = harness.install("acacia-ui-fixture-other.ui", &["panel"]);
    let canvas = harness.mount(&[FIXTURE_TAG, "panel", "div"]);
    let surfaces = harness.nodes_with_tag(canvas, FIXTURE_TAG);
    let panels = harness.nodes_with_tag(canvas, "panel");
    harness.run();

    let mine = harness.take_calls();
    assert!(matches!(mine[0], Call::Mount(element) if element.node == surfaces[0]));
    assert_eq!(updated(&mine[1]), surfaces);

    let theirs = std::mem::take(&mut other.lock().expect("readable").calls);
    assert!(matches!(theirs[0], Call::Mount(element) if element.node == panels[0]));
    assert_eq!(updated(&theirs[1]), panels);
}

#[test]
fn registering_a_key_twice_keeps_one_package() {
    let mut extensions = UIMountedExtensions::new();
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
    let instance = MountedUIInstance::mount(&mut world, canvas, built(&[FIXTURE_TAG]), None);
    let mut store = UIDocumentStore::new();
    store.insert(canvas, instance);
    world.insert_resource(store);
    world.insert_resource(UIMountedExtensions::new());

    ui_extension_system(&mut world);

    assert!(world.get_resource::<UIDocumentStore>().is_some());
    assert!(world.get_resource::<UIExtensionAttachments>().is_none());
}

#[test]
fn attaching_a_source_registers_it_and_repaints_the_element() {
    let mut harness = Harness::new();
    harness.set_action(Action::Attach);
    let canvas = harness.mount(&[FIXTURE_TAG]);
    let surface = harness.nodes_with_tag(canvas, FIXTURE_TAG)[0];
    harness.run();

    assert_eq!(harness.source_count(), 1);
    let id = harness.attached(canvas, surface).expect("the element presents one");
    let store = harness.world.get_resource::<UIDocumentStore>().expect("installed");
    let instance = store.get(canvas).expect("mounted");
    assert_eq!(id.element, surface);
    assert_eq!(id.window, instance.target_window);
    assert!(
        harness
            .world
            .get::<crate::components::UILayoutState>(surface)
            .unwrap()
            .dirty()
            .intersects(DirtyFlags::PAINT_DIRTY)
    );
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
    assert_eq!(harness.refusals(), vec![UIExtensionRefusal::AlreadyAttached]);
    assert_eq!(harness.source_count(), 1);
}

#[test]
fn detaching_gives_the_element_back_to_its_style() {
    let mut harness = Harness::new();
    harness.set_action(Action::Attach);
    let canvas = harness.mount(&[FIXTURE_TAG]);
    let surface = harness.nodes_with_tag(canvas, FIXTURE_TAG)[0];
    harness.run();
    assert_eq!(harness.source_count(), 1);

    harness.set_action(Action::Detach);
    harness.run();

    assert_eq!(harness.source_count(), 0);
    assert_eq!(harness.attached(canvas, surface), None);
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
    let before_node = harness.nodes_with_tag(canvas, FIXTURE_TAG)[0];
    harness.run();
    let before = harness.attached(canvas, before_node).expect("attached");

    harness.remount(canvas, &[FIXTURE_TAG]);
    let after_node = harness.nodes_with_tag(canvas, FIXTURE_TAG)[0];
    harness.run();
    let after = harness.attached(canvas, after_node).expect("attached again");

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
    let before_node = harness.nodes_with_tag(canvas, FIXTURE_TAG)[0];
    harness.run();
    let before = harness.attached(canvas, before_node).unwrap();
    let _ = harness.take_calls();
    // Spawn the fresh mount before unmounting the previous one so its entities
    // start at generation one while occupying distinct slots.
    let fresh = MountedUIInstance::mount(&mut harness.world, canvas, built(&["div", FIXTURE_TAG]), None);
    UIDocumentStore::mount(&mut harness.world, canvas, fresh);
    let after_node = harness.nodes_with_tag(canvas, FIXTURE_TAG)[0];
    harness.run();
    let after = harness.attached(canvas, after_node).unwrap();
    assert_eq!(before.element.generation(), after.element.generation());
    assert_ne!(before.element.index(), after.element.index());
    assert_eq!(harness.source_count(), 1);
    let calls = harness.take_calls();
    assert!(matches!(calls[0], Call::Unmount(element) if element.element == before.element));
    assert!(matches!(calls[1], Call::Mount(element) if element.element == after.element));
    assert_eq!(updated(&calls[2]), vec![after_node]);
}
