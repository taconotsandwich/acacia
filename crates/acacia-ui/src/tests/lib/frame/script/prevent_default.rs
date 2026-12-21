use acacia_ui_api::{
    UIDispatchOutcome, UIListenerCall, UIListenerCallback, UIListenerHostKind, UIListenerOptions,
};

const CHECKBOX: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; }
#box { display: block; width: 40px; height: 20px; }
</style></head><body><input id="box" type="checkbox"></body></html>"#;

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
    let node = state.query_selector(world, "#box").expect("the document authors #box");
    state.is_checked(world, node)
}

/// Put a `once` listener on `element`'s slot, the way a script's direct
/// registration does.
fn listen_once(
    world: &mut World,
    element: UIElementId,
    event_type: &str,
    listener: std::sync::Arc<dyn UIListenerCallback>,
) {
    let canvas = {
        let store = world.resource::<UIDocumentStore>();
        acacia_ui_mount::presentation::element_owner(world, &store, element).expect("the element is mounted")
    };
    let options = UIListenerOptions {
        capture: false.into(),
        passive: false.into(),
        once: true.into(),
    };
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        state
            .add_event_listener(world, element, event_type, options, listener)
            .expect("the element hears the event");
    })
    .expect("the canvas is mounted");
}

struct CheckboxListener {
    canvas: Entity,
    cancel: bool,
}

impl UIListenerCallback for CheckboxListener {
    fn call(&self, world: &mut World, call: UIListenerCall<'_>, outcome: &mut UIDispatchOutcome) {
        let mut event = acacia_ui_api::UIEvent::from_listener_call(&call, outcome).unwrap();
        assert!(event.cancelable());
        assert_eq!(event.target(), event.current_target());
        assert!(box_checked(world, self.canvas), "the checkbox is preactivated during dispatch");
        if self.cancel {
            event.prevent_default();
        }
        assert_eq!(event.default_prevented(), self.cancel);
        event.write_dispatch_outcome(outcome);
    }

    fn owner(&self) -> UIListenerHostKind {
        UIListenerHostKind::Engine
    }
}

#[test]
fn a_listener_can_roll_back_checkbox_activation_in_the_release_frame() {
    let (mut world, canvas) = world(CHECKBOX);
    let element = world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle(&world, "box")
        .unwrap();
    for cancel in [true, false] {
        let listener = std::sync::Arc::new(CheckboxListener { canvas, cancel });
        listen_once(&mut world, element, "click", listener);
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
    impl UIListenerCallback for React {
        fn call(&self, world: &mut World, call: UIListenerCall<'_>, _: &mut UIDispatchOutcome) {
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
                let canvas = acacia_ui_mount::presentation::element_owner(world, &store, self.input).unwrap();
                let state = store.get(canvas).unwrap();
                assert_eq!(
                    acacia_ui_mount::presentation_text(world, state, self.input).unwrap(),
                    "written during click"
                );
                assert!(state.popups.is_open(state.resolve(world, self.modal).unwrap()));
            }
        }
        fn owner(&self) -> UIListenerHostKind {
            UIListenerHostKind::Engine
        }
    }

    let page = CHECKBOX.replace(
        "</body>",
        r#"<input id="field" type="text"><dialog id="modal"></dialog></body>"#,
    );
    let (mut world, canvas) = world(&page);
    let [button, input, modal] = {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        ["box", "field", "modal"].map(|name| state.element_handle(&world, name).unwrap())
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let react = Arc::new(React { input, modal, seen: seen.clone() });
    for (element, event_type) in [(button, "click"), (input, "focus")] {
        listen_once(&mut world, element, event_type, react.clone());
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
    impl UIListenerCallback for Despawn {
        fn call(&self, world: &mut World, _: UIListenerCall<'_>, _: &mut UIDispatchOutcome) {
            assert!(world.despawn(self.0));
        }
        fn owner(&self) -> UIListenerHostKind {
            UIListenerHostKind::Engine
        }
    }

    let html = CHECKBOX.replace(
        r#"<input id="box" type="checkbox">"#,
        r#"<form><button id="box" type="submit">Go</button></form>"#,
    );
    let (mut world, canvas) = world(&html);
    let button = world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .unwrap()
        .element_handle(&world, "box")
        .unwrap();
    let despawn = std::sync::Arc::new(Despawn(canvas));
    listen_once(&mut world, button, "click", despawn);
    pointer_on_box(&mut world, true);
    frame(&mut world);
    pointer_on_box(&mut world, false);
    frame(&mut world);
    assert!(!world.is_alive(canvas));
    assert!(!published(&world).iter().any(|event| event.event_type() == "submit"));
}
