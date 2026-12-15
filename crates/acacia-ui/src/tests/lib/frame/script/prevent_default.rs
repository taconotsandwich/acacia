use acacia_ui_api::{
    UIDispatchOutcome, UIListenerCall, UIListenerHost, UIListenerHostKind,
    UIListenerHosts, UIListenerId, UIListenerOptions,
};

const CHECKBOX: &str = r#"<html><head><style>
html, body { margin: 0; }
#box { display: block; width: 40px; height: 20px; }
</style></head><body><input id="box" type="checkbox" acacia-on="click"></body></html>"#;

/// Hold the primary button down on `#box`, or let it go, for the next frame
/// to route.
fn pointer_on_box(world: &mut World, held: bool) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(PRIMARY_WINDOW_ID, [10.0, 10.0], if held { &["LeftButton"] } else { &[] });
}

fn box_checked(world: &World, canvas: Entity) -> bool {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    let node = state.dom().query_selector("#box").expect("the document authors #box");
    state.is_checked(node)
}

struct CheckboxListener {
    canvas: Entity,
    cancel: bool,
}

impl UIListenerHost for CheckboxListener {
    fn dispatch(&self, world: &mut World, calls: &[UIListenerCall<'_>], outcome: &mut UIDispatchOutcome) {
        assert_eq!(calls.len(), 1);
        let mut event = acacia_ui_script::UIEvent::new(world, calls[0], outcome).unwrap();
        assert!(event.cancelable());
        assert_eq!(event.target(), event.current_target());
        assert!(box_checked(world, self.canvas), "the checkbox is preactivated during dispatch");
        if self.cancel {
            event.prevent_default();
        }
        assert_eq!(event.default_prevented(), self.cancel);
    }

    fn remove(&self, _: &mut World, _: UIListenerId) {}
}

#[test]
fn a_listener_can_roll_back_checkbox_activation_in_the_release_frame() {
    let (mut world, canvas) = world(CHECKBOX);
    let element = world.resource::<UIDocumentStore>().get(canvas).unwrap().element_handle("box").unwrap();
    for cancel in [true, false] {
        let mut hosts = UIListenerHosts::default();
        hosts.set(UIListenerHostKind::Rust, CheckboxListener { canvas, cancel });
        world.insert_resource(hosts);
        queue(&mut world, |commands| commands.add_event_listener(
            element,
            UIEventId::Click,
            UIEventPhase::End,
            UIListenerOptions { capture: false.into(), passive: false.into(), once: true.into() },
            UIListenerHostKind::Rust,
        ));
        pointer_on_box(&mut world, true);
        frame(&mut world);
        pointer_on_box(&mut world, false);
        frame(&mut world);
        assert_eq!(box_checked(&world, canvas), !cancel);
    }
}


#[test]
fn listener_mutations_are_visible_before_queued_focus_dispatch() {
    use std::sync::{Arc, Mutex};

    struct React {
        input: acacia_ui_api::UIElementId,
        modal: acacia_ui_api::UIElementId,
        seen: Arc<Mutex<Vec<UIEventId>>>,
    }
    impl UIListenerHost for React {
        fn dispatch(&self, world: &mut World, calls: &[UIListenerCall<'_>], _: &mut UIDispatchOutcome) {
            let call = calls[0];
            self.seen.lock().unwrap().push(call.action.event);
            if call.action.event == UIEventId::Click {
                let commands = world.resource_mut::<UIPresentationCommands>();
                commands.focus(self.input);
                commands.set_text(self.input, "written during click");
                commands.open_modal(self.modal, None);
                ui_script_command_system(world);
                assert_eq!(*self.seen.lock().unwrap(), [UIEventId::Click]);
            } else {
                let store = world.resource::<UIDocumentStore>();
                let canvas = acacia_ui_mount::presentation::element_owner(&store, self.input).unwrap();
                let state = store.get(canvas).unwrap();
                assert_eq!(
                    acacia_ui_mount::presentation_text(state, self.input).unwrap(),
                    "written during click"
                );
                assert!(state.popups.is_open(state.resolve(self.modal).unwrap()));
            }
        }
        fn remove(&self, _: &mut World, _: UIListenerId) {}
    }

    let page = CHECKBOX.replace(
        "</body>",
        r#"<input id="field" type="text"><dialog id="modal"></dialog></body>"#,
    );
    let (mut world, canvas) = world(&page);
    let [button, input, modal] = {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        ["box", "field", "modal"].map(|name| state.element_handle(name).unwrap())
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut hosts = UIListenerHosts::default();
    hosts.set(UIListenerHostKind::Rust, React { input, modal, seen: seen.clone() });
    world.insert_resource(hosts);
    for (element, event, phase) in [
        (button, UIEventId::Click, UIEventPhase::End),
        (input, UIEventId::Focus, UIEventPhase::Start),
    ] {
        queue(&mut world, |commands| commands.add_event_listener(
            element, event, phase,
            UIListenerOptions { capture: false.into(), passive: false.into(), once: true.into() },
            UIListenerHostKind::Rust,
        ));
    }
    pointer_on_box(&mut world, true);
    frame(&mut world);
    pointer_on_box(&mut world, false);
    frame(&mut world);
    assert_eq!(*seen.lock().unwrap(), [UIEventId::Click, UIEventId::Focus]);
}

#[test]
fn a_listener_can_despawn_the_canvas_before_a_click_default() {
    struct Despawn(Entity);
    impl UIListenerHost for Despawn {
        fn dispatch(&self, world: &mut World, _: &[UIListenerCall<'_>], _: &mut UIDispatchOutcome) {
            assert!(world.despawn(self.0));
        }
        fn remove(&self, _: &mut World, _: UIListenerId) {}
    }

    let html = CHECKBOX.replace(
        r#"<input id="box" type="checkbox" acacia-on="click">"#,
        r#"<form><button id="box" type="submit">Go</button></form>"#,
    );
    let (mut world, canvas) = world(&html);
    let button = world.resource::<UIDocumentStore>().get(canvas).unwrap().element_handle("box").unwrap();
    let mut hosts = UIListenerHosts::default();
    hosts.set(UIListenerHostKind::Rust, Despawn(canvas));
    world.insert_resource(hosts);
    queue(&mut world, |commands| commands.add_event_listener(
        button, UIEventId::Click, UIEventPhase::End,
        UIListenerOptions { capture: false.into(), passive: false.into(), once: true.into() },
        UIListenerHostKind::Rust,
    ));
    pointer_on_box(&mut world, true);
    frame(&mut world);
    pointer_on_box(&mut world, false);
    frame(&mut world);
    assert!(!world.is_alive(canvas));
    assert!(!published(&world).iter().any(|action| action.what().0 == UIEventId::Submit));
}
