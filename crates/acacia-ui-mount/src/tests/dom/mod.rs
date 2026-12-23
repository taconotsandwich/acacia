//! Unit tests for direct ECS DOM operations and thin [`Document`] / [`Element`]
//! handles.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};

use acacia_core::Entity;
use acacia_ecs::{World, WorldAccess};
use acacia_events::EngineEventQueue;
use acacia_ui_api::{
    UICommandError, UIDispatchOutcome, UIDispatchPhase, UIEvent, UIListenerCall, UIListenerCallback,
    UIListenerHostKind, UIListenerOptions,
};

use crate::dom::DeferredDomOp;
use crate::engine::{document_deferred, document_from_world};
use crate::{MountedUIInstance, UIDocumentStore, UIPackageDescriptor, UIPackageRegistry};

mod deferred;
mod visibility;

const MARKUP: &str = r#"<!DOCTYPE html>
<html>
<body>
  <div id="root-panel" class="panel primary" style="width: 120px; color: red;">
    <span id="label">hello</span>
    <button id="btn" type="button">click</button>
    <input id="text" type="text" value="abc" />
    <input id="check" type="checkbox" />
    <details id="disc"><summary>Title</summary><p>Body</p></details>
    <div id="pop" popover="manual">Popover</div>
    <dialog id="dlg">Dialog</dialog>
  </div>
</body>
</html>"#;

fn mount_world(markup: &str) -> (World, Entity) {
    let mut world = World::new();
    crate::register_ui_element_components(&mut world);
    world.insert_resource(EngineEventQueue::new());
    let canvas = world.spawn();
    let doc_asset = Arc::new(crate::test_support::document(markup));
    let instance = MountedUIInstance::mount(&mut world, canvas, doc_asset, None);
    let mut store = UIDocumentStore::new();
    store.insert(canvas, instance);
    world.insert_resource(store);
    (world, canvas)
}

#[test]
fn create_append_query_and_remove_elements() {
    let (mut world, canvas) = mount_world(MARKUP);
    let doc = document_from_world(&mut world, canvas);
    assert!(doc.is_mounted());
    assert!(doc.document_instance().is_some());

    // Unknown and document-frame tags are refused.
    assert_eq!(
        doc.create_element("not-a-tag").err(),
        Some(UICommandError::TopologyMutation)
    );
    assert_eq!(doc.create_element("html").err(), Some(UICommandError::TopologyMutation));
    assert_eq!(doc.create_element("body").err(), Some(UICommandError::TopologyMutation));
    assert_eq!(
        doc.create_element("template").err(),
        Some(UICommandError::TopologyMutation)
    );

    let panel = doc.get_element_by_id("root-panel").expect("panel exists");
    let item = doc.create_element("DIV").expect("known core tag");
    assert_eq!(item.tag_name(), "div");
    assert!(item.parent_element().is_none());

    item.set_attribute("id", "dyn-item").expect("set id");
    item.set_attribute("data-role", "card").expect("set custom attr");
    item.class_list().add("dynamic").expect("add class");
    item.set_text_content("created").expect("set dynamic text");

    // Self-append and root-append are refused.
    assert_eq!(item.append(&item), Err(UICommandError::TopologyMutation));
    let root = doc.root().expect("root exists");
    assert_eq!(panel.append(&root), Err(UICommandError::TopologyMutation));

    panel.append(&item).expect("append detached child");
    assert_eq!(item.parent_element().map(|e| e.entity()), Some(panel.entity()));

    // Cycle append is refused.
    assert_eq!(item.append(&panel), Err(UICommandError::TopologyMutation));

    // Query methods find the dynamically attached element.
    assert_eq!(
        doc.get_element_by_id("dyn-item").map(|e| e.entity()),
        Some(item.entity())
    );
    assert_eq!(doc.query_selector(".dynamic").map(|e| e.entity()), Some(item.entity()));
    assert_eq!(
        panel
            .query_selector_all("[data-role=\"card\"]")
            .iter()
            .map(crate::Element::entity)
            .collect::<Vec<_>>(),
        vec![item.entity()]
    );
    assert_eq!(item.id(), "dyn-item");
    assert_eq!(item.text_content(), "created");
    assert_eq!(item.get_attribute("data-role").as_deref(), Some("card"));
    assert!(item.has_attribute("data-role"));

    // Root cannot be removed; dynamic child can be removed and despawned.
    assert_eq!(root.remove(), Err(UICommandError::TopologyMutation));
    item.remove().expect("remove dynamic child");
    assert!(doc.get_element_by_id("dyn-item").is_none());
    assert!(doc.get_element(item.entity()).is_none());
}

#[test]
fn create_element_accepts_package_registered_tags() {
    let (mut world, canvas) = mount_world(MARKUP);
    let mut registry = UIPackageRegistry::new();
    registry.register(UIPackageDescriptor {
        owner: "test-pkg".to_owned(),
        schema_version: 0,
        runtime_extension: None,
        elements: vec!["x-custom-widget".to_owned()],
    });
    world.insert_resource(registry);

    let doc = document_from_world(&mut world, canvas);
    let el = doc.create_element("x-custom-widget").expect("package tag allowed");
    assert_eq!(el.tag_name(), "x-custom-widget");
}

#[test]
fn clone_node_shallow_and_deep() {
    let (mut world, canvas) = mount_world(MARKUP);
    let doc = document_from_world(&mut world, canvas);
    let panel = doc.get_element_by_id("root-panel").expect("panel");

    let parent = doc.create_element("div").expect("div");
    parent.class_list().add("card").expect("class");
    let child = doc.create_element("span").expect("span");
    child.set_text_content("inside").expect("text");
    parent.append(&child).expect("append child");
    panel.append(&parent).expect("append parent");

    let shallow = parent.clone_node(false).expect("shallow clone");
    assert!(shallow.class_list().contains("card"));
    assert!(shallow.parent_element().is_none());
    assert!(shallow.query_selector("span").is_none());

    let deep = parent.clone_node(true).expect("deep clone");
    assert!(deep.class_list().contains("card"));
    assert!(deep.parent_element().is_none());
    let cloned_span = deep.query_selector("span").expect("cloned child span");
    assert_ne!(cloned_span.entity(), child.entity());
    assert_eq!(cloned_span.text_content(), "inside");

    panel.append(&deep).expect("append deep clone");
    assert_eq!(panel.query_selector_all(".card").len(), 2);
}

#[test]
fn class_list_and_inline_style_declaration_operations() {
    let (mut world, canvas) = mount_world(MARKUP);
    let doc = document_from_world(&mut world, canvas);
    let panel = doc.get_element_by_id("root-panel").expect("panel");

    let classes = panel.class_list();
    assert!(classes.contains("panel"));
    assert!(classes.contains("primary"));
    assert!(!classes.contains("active"));

    classes.add("active").expect("add");
    assert!(classes.contains("active"));
    assert_eq!(classes.toggle("active", None), Ok(false));
    assert!(!classes.contains("active"));
    assert_eq!(classes.toggle("active", Some(true)), Ok(true));
    assert!(classes.contains("active"));
    assert_eq!(classes.replace("primary", "secondary"), Ok(true));
    assert!(!classes.contains("primary"));
    assert!(classes.contains("secondary"));
    assert_eq!(classes.replace("missing", "other"), Ok(false));
    classes.remove("secondary").expect("remove");
    assert!(!classes.contains("secondary"));

    let style = panel.style();
    assert_eq!(style.get_property_value("width"), "120px");
    style.set_property("height", "48px").expect("set height");
    assert_eq!(style.get_property_value("height"), "48px");
    style.set_property("--accent", "#ff0088").expect("set custom prop");
    assert_eq!(style.get_property_value("--accent"), "#ff0088");
    let removed = style.remove_property("width").expect("remove width");
    assert_eq!(removed, "120px");
    assert_eq!(style.get_property_value("width"), "");
    // Empty value removes the property per CSSOM setProperty.
    style.set_property("height", "").expect("empty removes height");
    assert_eq!(style.get_property_value("height"), "");
}

#[test]
fn control_properties_focus_and_popups() {
    let (mut world, canvas) = mount_world(MARKUP);
    let doc = document_from_world(&mut world, canvas);

    let text = doc.get_element_by_id("text").expect("text input");
    assert_eq!(text.value(), "abc");
    text.set_value("xyz").expect("set value");
    assert_eq!(text.value(), "xyz");
    assert!(!text.read_only());
    text.set_read_only(true).expect("set readonly");
    assert!(text.read_only());
    text.set_input_mode("numeric").expect("set inputmode");
    assert_eq!(text.input_mode(), "numeric");

    let check = doc.get_element_by_id("check").expect("checkbox");
    assert!(!check.checked());
    check.set_checked(true).expect("set checked");
    assert!(check.checked());
    assert!(check.enabled());
    assert!(!check.disabled());
    check.set_disabled(true).expect("disable");
    assert!(check.disabled());
    assert!(!check.enabled());

    let disc = doc.get_element_by_id("disc").expect("details");
    assert!(!disc.expanded());
    disc.set_expanded(true).expect("expand details");
    assert!(disc.expanded());

    let btn = doc.get_element_by_id("btn").expect("button");
    btn.focus().expect("focus button");
    assert_eq!(doc.active_element().map(|e| e.entity()), Some(btn.entity()));
    assert_eq!(btn.blur(), Ok(true));
    assert!(doc.active_element().is_none());

    let pop = doc.get_element_by_id("pop").expect("popover");
    assert_eq!(pop.toggle_popover(None), Ok(true));
    assert_eq!(pop.toggle_popover(None), Ok(false));
    pop.show_popover().expect("show popover");
    assert_eq!(pop.hide_popover(), Ok(true));

    let dlg = doc.get_element_by_id("dlg").expect("dialog");
    dlg.show_modal().expect("show modal");
    assert_eq!(dlg.close(), Ok(true));
}

#[derive(Clone)]
struct RecordingListener {
    log: Arc<Mutex<Vec<(Entity, UIDispatchPhase, String)>>>,
    prevent_default: bool,
    stop_propagation: bool,
}

impl UIListenerCallback for RecordingListener {
    fn call(&self, _world: &mut World, call: UIListenerCall<'_>, outcome: &mut UIDispatchOutcome) {
        let mut event = acacia_ui_api::engine::event_for_listener_call(&call, outcome);
        self.log.lock().unwrap().push((
            event.current_target(),
            event.dispatch_phase(),
            event.event_type().to_owned(),
        ));
        if self.prevent_default {
            event.prevent_default();
        }
        if self.stop_propagation {
            event.stop_propagation();
        }
        acacia_ui_api::engine::write_event_dispatch_outcome(&event, outcome);
    }

    fn owner(&self) -> UIListenerHostKind {
        UIListenerHostKind::Engine
    }
}

#[test]
fn dispatch_event_captures_targets_bubbles_and_cancels() {
    let (mut world, canvas) = mount_world(MARKUP);
    let doc = document_from_world(&mut world, canvas);
    let panel = doc.get_element_by_id("root-panel").expect("panel");
    let btn = doc.get_element_by_id("btn").expect("btn");
    let log = Arc::new(Mutex::new(Vec::new()));

    let capture_cb = acacia_ui_api::engine::ui_listener(Arc::new(RecordingListener {
        log: Arc::clone(&log),
        prevent_default: false,
        stop_propagation: false,
    }));
    let target_cb = acacia_ui_api::engine::ui_listener(Arc::new(RecordingListener {
        log: Arc::clone(&log),
        prevent_default: true,
        stop_propagation: false,
    }));
    let bubble_cb = acacia_ui_api::engine::ui_listener(Arc::new(RecordingListener {
        log: Arc::clone(&log),
        prevent_default: false,
        stop_propagation: false,
    }));

    let default_opts = UIListenerOptions {
        capture: false,
        passive: false,
        once: false,
    };
    let capture_opts = UIListenerOptions {
        capture: true,
        passive: false,
        once: false,
    };

    panel
        .add_event_listener("custom-ping", capture_opts, capture_cb)
        .expect("capture listener");
    btn.add_event_listener("custom-ping", default_opts, target_cb)
        .expect("target listener");
    let bubble_id = panel
        .add_event_listener("custom-ping", default_opts, bubble_cb)
        .expect("bubble listener");

    let mut event = UIEvent::new("custom-ping", true, true);
    let not_canceled = btn.dispatch_event(&mut event).expect("dispatch");
    assert!(!not_canceled);
    assert!(event.default_prevented());
    assert!(!event.is_trusted());
    assert_eq!(
        *log.lock().unwrap(),
        vec![
            (panel.entity(), UIDispatchPhase::Capture, "custom-ping".to_owned()),
            (btn.entity(), UIDispatchPhase::Target, "custom-ping".to_owned()),
            (panel.entity(), UIDispatchPhase::Bubble, "custom-ping".to_owned()),
        ]
    );

    assert!(panel.remove_event_listener(bubble_id));
    log.lock().unwrap().clear();
    let mut non_bubbling = UIEvent::new("custom-ping", false, false);
    assert_eq!(btn.dispatch_event(&mut non_bubbling), Ok(true));
    assert!(!non_bubbling.default_prevented());
    assert_eq!(
        *log.lock().unwrap(),
        vec![
            (panel.entity(), UIDispatchPhase::Capture, "custom-ping".to_owned()),
            (btn.entity(), UIDispatchPhase::Target, "custom-ping".to_owned()),
        ]
    );
}

#[test]
fn deferred_document_reserves_entities_and_applies_on_flush() {
    thread_local! {
        static OPS: RefCell<Vec<DeferredDomOp>> = const { RefCell::new(Vec::new()) };
    }
    fn push(_reserved: Vec<Entity>, op: DeferredDomOp) {
        OPS.with(|ops| ops.borrow_mut().push(op));
    }

    let (mut world, canvas) = mount_world(MARKUP);
    let log = Arc::new(Mutex::new(Vec::new()));
    let (created_entity, listener_id) = {
        let access = WorldAccess::from_shared(&world);
        let doc = document_deferred(access, canvas, push);
        let panel = doc.get_element_by_id("root-panel").expect("panel");
        let item = doc.create_element("span").expect("create span");
        item.set_attribute("id", "deferred-span").expect("set id");
        item.set_text_content("from-script").expect("set text");
        let listener = acacia_ui_api::engine::ui_listener(Arc::new(RecordingListener {
            log: Arc::clone(&log),
            prevent_default: false,
            stop_propagation: false,
        }));
        let opts = UIListenerOptions {
            capture: false,
            passive: false,
            once: false,
        };
        let listener_id = item
            .add_event_listener("deferred-ping", opts, listener)
            .expect("register listener on reserved element");
        panel.append(&item).expect("append");
        (item.entity(), listener_id)
    };

    let queued: Vec<DeferredDomOp> = OPS.with(|ops| ops.borrow_mut().drain(..).collect());
    assert!(!queued.is_empty());
    for op in queued {
        op(&mut world);
    }

    let doc = document_from_world(&mut world, canvas);
    let resolved = doc.get_element_by_id("deferred-span").expect("deferred span exists");
    assert_eq!(resolved.entity(), created_entity);
    assert_eq!(resolved.text_content(), "from-script");
    assert_eq!(resolved.tag_name(), "span");
    let mut ping = UIEvent::new("deferred-ping", false, false);
    assert_eq!(resolved.dispatch_event(&mut ping), Ok(true));
    assert_eq!(
        *log.lock().unwrap(),
        vec![(created_entity, UIDispatchPhase::Target, "deferred-ping".to_owned())]
    );
    assert!(resolved.remove_event_listener(listener_id));
}

#[test]
fn a_listener_without_an_event_type_is_refused() {
    fn push(_reserved: Vec<Entity>, _op: DeferredDomOp) {}
    let listener = || {
        acacia_ui_api::engine::ui_listener(Arc::new(RecordingListener {
            log: Arc::default(),
            prevent_default: false,
            stop_propagation: false,
        }))
    };
    let options = UIListenerOptions::default();
    let (mut world, canvas) = mount_world(MARKUP);

    let doc = document_from_world(&mut world, canvas);
    let btn = doc.get_element_by_id("btn").expect("btn");
    assert_eq!(
        btn.add_event_listener("", options, listener()),
        Err(UICommandError::EmptyEventType)
    );

    let doc = document_deferred(WorldAccess::from_shared(&world), canvas, push);
    let mounted = doc.get_element_by_id("btn").expect("btn");
    let queued = doc.create_element("span").expect("create span");
    for element in [mounted, queued] {
        assert_eq!(
            element.add_event_listener("", options, listener()),
            Err(UICommandError::EmptyEventType)
        );
    }
}
