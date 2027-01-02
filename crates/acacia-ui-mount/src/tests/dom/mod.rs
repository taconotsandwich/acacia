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
use crate::{MountedUIInstance, UIDocumentStore};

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
fn queries_find_an_element_by_what_a_script_writes_on_it() {
    let (mut world, canvas) = mount_world(MARKUP);
    let doc = document_from_world(&mut world, canvas);
    assert!(doc.is_mounted());
    assert!(doc.document_instance().is_some());

    let panel = doc.get_element_by_id("root-panel").expect("panel exists");
    let label = doc.get_element_by_id("label").expect("label exists");
    assert_eq!(label.tag_name(), "span");
    assert_eq!(label.parent_element().map(|e| e.entity()), Some(panel.entity()));

    label.set_attribute("data-role", "card").expect("set custom attr");
    label.class_list().add("written").expect("add class");
    label.set_text_content("written").expect("set text");

    assert_eq!(doc.query_selector(".written").map(|e| e.entity()), Some(label.entity()));
    assert_eq!(
        panel
            .query_selector_all("[data-role=\"card\"]")
            .iter()
            .map(crate::Element::entity)
            .collect::<Vec<_>>(),
        vec![label.entity()]
    );
    assert_eq!(label.id(), "label");
    assert_eq!(label.text_content(), "written");
    assert_eq!(label.get_attribute("data-role").as_deref(), Some("card"));
    assert!(label.has_attribute("data-role"));
    label.remove_attribute("data-role").expect("remove custom attr");
    assert!(!label.has_attribute("data-role"));
    assert!(panel.query_selector("[data-role]").is_none());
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
    assert_eq!(classes.toggle("active", None), Ok(()));
    assert!(!classes.contains("active"));
    assert_eq!(classes.toggle("active", Some(true)), Ok(()));
    assert!(classes.contains("active"));
    assert_eq!(classes.replace("primary", "secondary"), Ok(()));
    assert!(!classes.contains("primary"));
    assert!(classes.contains("secondary"));
    assert_eq!(classes.replace("missing", "other"), Ok(()));
    classes.remove("secondary").expect("remove");
    assert!(!classes.contains("secondary"));

    let style = panel.style();
    assert_eq!(style.get_property_value("width"), "120px");
    style.set_property("height", "48px").expect("set height");
    assert_eq!(style.get_property_value("height"), "48px");
    style.set_property("--accent", "#ff0088").expect("set custom prop");
    assert_eq!(style.get_property_value("--accent"), "#ff0088");
    style.remove_property("width").expect("remove width");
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
    assert!(!check.disabled());
    check.set_disabled(true).expect("disable");
    assert!(check.disabled());
    check.set_disabled(false).expect("enable");
    assert!(!check.disabled());

    let disc = doc.get_element_by_id("disc").expect("details");
    assert!(!disc.expanded());
    disc.set_expanded(true).expect("expand details");
    assert!(disc.expanded());

    let btn = doc.get_element_by_id("btn").expect("button");
    btn.focus().expect("focus button");
    assert_eq!(doc.active_element().map(|e| e.entity()), Some(btn.entity()));
    assert_eq!(btn.blur(), Ok(()));
    assert!(doc.active_element().is_none());

    let pop = doc.get_element_by_id("pop").expect("popover");
    let open = || doc.with_instance(|_, state| state.popups.is_open(pop.entity()));
    assert_eq!(open(), Some(false));
    assert_eq!(pop.toggle_popover(None), Ok(()));
    assert_eq!(open(), Some(true));
    assert_eq!(pop.toggle_popover(None), Ok(()));
    assert_eq!(open(), Some(false));
    pop.show_popover().expect("show popover");
    assert_eq!(pop.hide_popover(), Ok(()));

    let dlg = doc.get_element_by_id("dlg").expect("dialog");
    dlg.show_modal().expect("show modal");
    assert_eq!(dlg.close(), Ok(()));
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

    let default_opts = UIListenerOptions::default()
        .with_capture(false)
        .with_passive(false)
        .with_once(false);
    let capture_opts = UIListenerOptions::default()
        .with_capture(true)
        .with_passive(false)
        .with_once(false);

    panel
        .add_event_listener("custom-ping", capture_opts, capture_cb)
        .expect("capture listener");
    btn.add_event_listener("custom-ping", default_opts, target_cb)
        .expect("target listener");
    let bubble_id = panel
        .add_event_listener("custom-ping", default_opts, bubble_cb)
        .expect("bubble listener");

    let (panel, btn) = (panel.entity(), btn.entity());
    let mut event = UIEvent::new("custom-ping", true, true);
    let not_canceled = crate::dom::ops::dispatch_event(&mut world, canvas, btn, &mut event).expect("dispatch");
    assert!(!not_canceled);
    assert!(event.default_prevented());
    assert!(!event.is_trusted());
    assert_eq!(
        *log.lock().unwrap(),
        vec![
            (panel, UIDispatchPhase::Capture, "custom-ping".to_owned()),
            (btn, UIDispatchPhase::Target, "custom-ping".to_owned()),
            (panel, UIDispatchPhase::Bubble, "custom-ping".to_owned()),
        ]
    );

    let doc = document_from_world(&mut world, canvas);
    let panel_element = doc.get_element(panel).expect("panel");
    let btn_element = doc.get_element(btn).expect("btn");
    assert!(panel_element.remove_event_listener(bubble_id));
    log.lock().unwrap().clear();
    let non_bubbling = UIEvent::new("custom-ping", false, false);
    assert_eq!(btn_element.dispatch_event(&non_bubbling), Ok(()));
    assert_eq!(
        *log.lock().unwrap(),
        vec![
            (panel, UIDispatchPhase::Capture, "custom-ping".to_owned()),
            (btn, UIDispatchPhase::Target, "custom-ping".to_owned()),
        ]
    );
}

#[test]
fn deferred_document_queues_writes_and_applies_them_on_flush() {
    thread_local! {
        static OPS: RefCell<Vec<DeferredDomOp>> = const { RefCell::new(Vec::new()) };
    }
    fn push(op: DeferredDomOp) {
        OPS.with(|ops| ops.borrow_mut().push(op));
    }

    let (mut world, canvas) = mount_world(MARKUP);
    let log = Arc::new(Mutex::new(Vec::new()));
    let (label_entity, listener_id) = {
        let access = WorldAccess::from_shared(&world);
        let doc = document_deferred(access, canvas, push);
        let label = doc.get_element_by_id("label").expect("label");
        label.set_attribute("data-from", "script").expect("set attribute");
        label.set_text_content("from-script").expect("set text");
        assert_eq!(label.text_content(), "hello", "a queued write waits for the flush");
        assert!(!label.has_attribute("data-from"));
        let listener = acacia_ui_api::engine::ui_listener(Arc::new(RecordingListener {
            log: Arc::clone(&log),
            prevent_default: false,
            stop_propagation: false,
        }));
        let opts = UIListenerOptions::default()
            .with_capture(false)
            .with_passive(false)
            .with_once(false);
        let listener_id = label
            .add_event_listener("deferred-ping", opts, listener)
            .expect("register listener on a mounted element");
        (label.entity(), listener_id)
    };

    let queued: Vec<DeferredDomOp> = OPS.with(|ops| ops.borrow_mut().drain(..).collect());
    assert_eq!(queued.len(), 2);
    for op in queued {
        op(&mut world);
    }

    let doc = document_from_world(&mut world, canvas);
    let resolved = doc.get_element(label_entity).expect("label is live");
    assert_eq!(resolved.get_attribute("data-from").as_deref(), Some("script"));
    assert_eq!(resolved.text_content(), "from-script");
    let ping = UIEvent::new("deferred-ping", false, false);
    assert_eq!(resolved.dispatch_event(&ping), Ok(()));
    assert_eq!(
        *log.lock().unwrap(),
        vec![(label_entity, UIDispatchPhase::Target, "deferred-ping".to_owned())]
    );
    assert!(resolved.remove_event_listener(listener_id));
}

#[test]
fn a_listener_without_an_event_type_is_refused() {
    fn push(_op: DeferredDomOp) {}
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
    assert_eq!(
        mounted.add_event_listener("", options, listener()),
        Err(UICommandError::EmptyEventType)
    );
}
