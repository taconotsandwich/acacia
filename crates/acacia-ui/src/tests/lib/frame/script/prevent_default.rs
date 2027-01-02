use acacia_ui_api::{UIDispatchOutcome, UIListenerCall, UIListenerCallback, UIListenerHostKind, UIListenerOptions};

const CHECKBOX: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; }
#box { display: block; width: 40px; height: 20px; }
</style></head><body><input id="box" type="checkbox"></body></html>"#;

/// Hold the primary button down on `#box`, or let it go, for the next frame
/// to route.
fn pointer_on_box(world: &mut World, held: bool) {
    let mut frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(
        PRIMARY_WINDOW_ID,
        [10.0, 10.0],
        if held { &["LeftButton"] } else { &[] },
    );
}

fn box_checked(world: &mut World, canvas: Entity) -> bool {
    document_from_world(world, canvas)
        .get_element_by_id("box")
        .expect("the document authors #box")
        .checked()
}

/// Put a `once` listener on the element named `id`, the way a script's DOM
/// registration does.
fn listen_once(
    world: &mut World,
    canvas: Entity,
    id: &str,
    event_type: &str,
    listener: std::sync::Arc<dyn UIListenerCallback>,
) {
    let doc = document_from_world(world, canvas);
    let target = doc.get_element_by_id(id).expect("the document authors the element");
    let options = UIListenerOptions::default()
        .with_capture(false)
        .with_passive(false)
        .with_once(true);
    target
        .add_event_listener(event_type, options, acacia_ui_api::engine::ui_listener(listener))
        .expect("the element hears the event");
}

struct CheckboxListener {
    canvas: Entity,
    cancel: bool,
}

impl UIListenerCallback for CheckboxListener {
    fn call(&self, world: &mut World, call: UIListenerCall<'_>, outcome: &mut UIDispatchOutcome) {
        let mut event = acacia_ui_api::engine::event_for_listener_call(&call, outcome);
        assert!(event.cancelable());
        assert_eq!(event.target(), event.current_target());
        assert!(
            box_checked(world, self.canvas),
            "the checkbox is preactivated during dispatch"
        );
        if self.cancel {
            event.prevent_default();
        }
        assert_eq!(event.default_prevented(), self.cancel);
        acacia_ui_api::engine::write_event_dispatch_outcome(&event, outcome);
    }

    fn owner(&self) -> UIListenerHostKind {
        UIListenerHostKind::Engine
    }
}

#[test]
fn a_listener_can_roll_back_checkbox_activation_in_the_release_frame() {
    let (mut world, canvas) = world(CHECKBOX);
    for cancel in [true, false] {
        let listener = std::sync::Arc::new(CheckboxListener { canvas, cancel });
        listen_once(&mut world, canvas, "box", "click", listener);
        pointer_on_box(&mut world, true);
        frame(&mut world);
        pointer_on_box(&mut world, false);
        frame(&mut world);
        assert_eq!(box_checked(&mut world, canvas), !cancel);
    }
}

#[test]
fn listener_mutations_are_visible_before_queued_focus_dispatch() {
    use std::sync::{Arc, Mutex};

    struct React {
        canvas: Entity,
        input: Entity,
        modal: Entity,
        seen: Arc<Mutex<Vec<String>>>,
    }
    impl UIListenerCallback for React {
        fn call(&self, world: &mut World, call: UIListenerCall<'_>, _: &mut UIDispatchOutcome) {
            self.seen.lock().unwrap().push(call.event.event_type().to_owned());
            if call.event.event_type() == "click" {
                let doc = document_from_world(world, self.canvas);
                let input = doc.get_element(self.input).unwrap();
                let modal = doc.get_element(self.modal).unwrap();
                input.focus().unwrap();
                input.set_value("written during click").unwrap();
                modal.show_modal().unwrap();
                assert_eq!(*self.seen.lock().unwrap(), ["click"]);
            } else {
                let value = document_from_world(world, self.canvas)
                    .get_element(self.input)
                    .unwrap()
                    .value();
                assert_eq!(value, "written during click");
                let store = world.resource::<UIDocumentStore>();
                let state = store.get(self.canvas).unwrap();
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
    let [input, modal] = {
        let doc = document_from_world(&mut world, canvas);
        ["field", "modal"].map(|name| doc.get_element_by_id(name).unwrap().entity())
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let react = Arc::new(React {
        canvas,
        input,
        modal,
        seen: seen.clone(),
    });
    for (id, event_type) in [("box", "click"), ("field", "focus")] {
        listen_once(&mut world, canvas, id, event_type, react.clone());
    }
    pointer_on_box(&mut world, true);
    frame(&mut world);
    pointer_on_box(&mut world, false);
    frame(&mut world);
    assert_eq!(*seen.lock().unwrap(), ["click", "focus"]);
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
    let despawn = std::sync::Arc::new(Despawn(canvas));
    listen_once(&mut world, canvas, "box", "click", despawn);
    pointer_on_box(&mut world, true);
    frame(&mut world);
    pointer_on_box(&mut world, false);
    frame(&mut world);
    assert!(!world.is_alive(canvas));
    assert!(!published(&world).iter().any(|event| event.event_type() == "submit"));
}
