use acacia_ui_api::{
    UiDispatchOutcome, UiListenerCall, UiListenerHost, UiListenerHostKind,
    UiListenerHosts, UiListenerId, UiListenerOptions,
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
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    let node = state.dom().query_selector("#box").expect("the document authors #box");
    state.is_checked(node)
}

struct CheckboxListener {
    canvas: Entity,
    cancel: bool,
}

impl UiListenerHost for CheckboxListener {
    fn dispatch(&self, world: &mut World, calls: &[UiListenerCall<'_>], outcome: &mut UiDispatchOutcome) {
        assert_eq!(calls.len(), 1);
        let mut event = acacia_ui_script::UiEvent::new(world, calls[0], outcome).unwrap();
        assert!(event.cancelable());
        assert_eq!(event.target(), event.current_target());
        assert!(box_checked(world, self.canvas), "the checkbox is preactivated during dispatch");
        if self.cancel {
            event.prevent_default();
        }
        assert_eq!(event.default_prevented(), self.cancel);
    }

    fn remove(&self, _: &mut World, _: UiListenerId) {}
}

#[test]
fn a_listener_can_roll_back_checkbox_activation_in_the_release_frame() {
    let (mut world, canvas) = world(CHECKBOX);
    let element = world.resource::<UiDocumentStore>().get(canvas).unwrap().element_handle("box").unwrap();
    for cancel in [true, false] {
        let mut hosts = UiListenerHosts::default();
        hosts.set(UiListenerHostKind::Rust, CheckboxListener { canvas, cancel });
        world.insert_resource(hosts);
        queue(&mut world, |commands| commands.add_event_listener(
            element,
            UiEventId::Click,
            UiEventPhase::End,
            UiListenerOptions { capture: false.into(), passive: false.into(), once: true.into() },
            UiListenerHostKind::Rust,
            UiListenerId::new(1),
        ));
        pointer_on_box(&mut world, true);
        frame(&mut world);
        pointer_on_box(&mut world, false);
        frame(&mut world);
        assert_eq!(box_checked(&world, canvas), !cancel);
    }
}
