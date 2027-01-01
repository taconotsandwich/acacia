//! A control a rebind captured is hidden from the UI until it is let go.

use acacia_input::rebind::InputRebindOptions;
use acacia_input::ui_bridge::UICapturedControls;
use acacia_input_core::PointerId;
use acacia_input_core::window_feed::{FeedTextEvent, WindowFeedFrame, WindowFramesFeed};
use acacia_window::{PointerButton, PointerKind, WindowTextEvent};

use super::*;
use crate::captured_controls::without_captured_controls;

const DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; position: relative; }
#field { position: absolute; left: 0; top: 0; width: 160px; height: 30px; }
#button { position: absolute; left: 0; top: 50px; width: 80px; height: 30px; }
</style></head><body><input id="field" type="text"></input><button id="button">Go</button></body></html>"#;

const ON_BUTTON: [f32; 2] = [20.0, 65.0];

/// A canvas mounting [`DOC`] with its field focused, whose window's keys and
/// buttons reach `Input` as they do in a game, and one action to rebind.
struct Rebinding {
    world: World,
    canvas: Entity,
    queue: Arc<Mutex<Vec<QueuedInputEvent>>>,
}

impl Rebinding {
    fn new() -> Self {
        let (mut world, canvas) = input_canvas(DOC, 200, 100);
        let field = node_index(&world, canvas, "#field");
        with_canvas_mut(&mut world, canvas, |world, state| {
            acacia_ui_mount::try_presentation_focus(world, state, None, canvas, field).unwrap();
        });

        let key = "gameplay/Dash";
        let action = ActionId::from_key(key);
        let mut map = ActionMap::new("gameplay");
        map.actions.insert(
            "Dash".to_owned(),
            ActionDef {
                name: "Dash".to_owned(),
                key: key.to_owned(),
                action_type: ActionType::Button,
                value_type: InputValueKind::Button,
                action_id: action,
            },
        );
        map.bindings.insert(
            action,
            vec![Binding {
                id: None,
                source: BindingSource::Simple {
                    path: "Keyboard/Space".to_owned(),
                },
                scheme: String::new(),
                processors: Vec::new(),
                interaction: None,
            }],
        );
        let mut input = InputState::new();
        input.action_maps.maps.insert("gameplay".to_owned(), map);
        let queue = Arc::new(Mutex::new(Vec::new()));
        input.set_provider(Box::new(SharedMockProvider {
            devices: MockProvider::with_keyboard_and_mouse().devices().to_vec(),
            queue: Arc::clone(&queue),
        }));
        world.insert_resource(input.into_input());
        let mut rig = Self { world, canvas, queue };
        rig.frame(&[]);
        rig
    }

    /// Waits for the next press to bind.
    fn listen(&mut self) {
        let mut input = self.world.resource_mut::<Input>();
        let input = InputState::of_mut(&mut input);
        let slot = input
            .binding_slot(
                input.primary_user(),
                ActionId::from_key("gameplay/Dash"),
                "",
                0,
                acacia_input::InputCompositePart::None,
            )
            .unwrap();
        input
            .start_rebind(
                &slot,
                InputRebindOptions {
                    cancel_with: Some("Keyboard/Escape".to_owned()),
                    ..Default::default()
                },
            )
            .unwrap();
    }

    /// Runs one frame of `events` and answers the key, press and click events
    /// the UI made of it.
    fn frame(&mut self, events: &[WindowEventKind]) -> Vec<(UIEventId, UIEventPhase)> {
        let mut frames = self.world.resource_mut::<WindowInputFrames>();
        frames.begin_frame();
        for kind in events {
            frames.ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind: kind.clone(),
            });
        }
        let frame = frames.get(PRIMARY_WINDOW_ID);
        let buttons = frame
            .and_then(|frame| frame.pointer(PointerId::MOUSE))
            .into_iter()
            .flat_map(|pointer| pointer.transitions())
            .map(|edge| {
                (
                    1,
                    format!("Mouse/{}", edge.button.control_name().unwrap()),
                    edge.pressed,
                )
            });
        let keys = frame
            .into_iter()
            .flat_map(|frame| frame.key_transitions())
            .map(|edge| (0, edge.control_path.clone(), edge.pressed));
        self.queue
            .lock()
            .unwrap()
            .extend(buttons.chain(keys).map(|(device, path, pressed)| QueuedInputEvent {
                device_id: InputDeviceId(device),
                control_path: path.into(),
                value: InputValue::Button(pressed),
            }));
        route_frame(&mut self.world);
        self.world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
            .iter()
            .map(|record| record.event.what())
            .filter(|(event, _)| matches!(event, UIEventId::Key | UIEventId::Press | UIEventId::Click))
            .collect()
    }

    fn typed(&self) -> String {
        let field = node_index(&self.world, self.canvas, "#field");
        canvas(&self.world, self.canvas)
            .direct_text_content(&self.world, field)
            .unwrap_or_default()
    }
}

fn key(name: &str, pressed: bool) -> WindowEventKind {
    WindowEventKind::KeyboardInput {
        control_path: format!("Keyboard/{name}"),
        pressed,
    }
}

fn key_text(text: &str) -> WindowEventKind {
    WindowEventKind::Text(WindowTextEvent::KeyText(text.to_owned()))
}

fn button(pressed: bool) -> WindowEventKind {
    WindowEventKind::PointerButton {
        pointer: PointerId::MOUSE,
        kind: PointerKind::Mouse,
        button: PointerButton::Left,
        pressed,
    }
}

fn pointer_at([x, y]: [f32; 2]) -> WindowEventKind {
    WindowEventKind::PointerMoved {
        pointer: PointerId::MOUSE,
        kind: PointerKind::Mouse,
        x,
        y,
        pressure: None,
    }
}

const KEY_DOWN: (UIEventId, UIEventPhase) = (UIEventId::Key, UIEventPhase::Start);
const KEY_UP: (UIEventId, UIEventPhase) = (UIEventId::Key, UIEventPhase::End);

#[test]
fn a_captured_key_reaches_no_field_until_it_is_pressed_again() {
    let mut rig = Rebinding::new();
    rig.listen();

    assert_eq!(rig.frame(&[key_text("w"), key("KeyW", true)]), []);
    assert_eq!(rig.frame(&[key_text("w"), key("KeyW", true)]), [], "the key repeats");
    assert_eq!(rig.frame(&[key("KeyW", false)]), []);
    assert_eq!(rig.typed(), "");

    assert_eq!(rig.frame(&[key_text("w"), key("KeyW", true)]), [KEY_DOWN]);
    assert_eq!(rig.frame(&[key("KeyW", false)]), [KEY_UP]);
    assert_eq!(rig.typed(), "w");
}

#[test]
fn the_key_that_cancels_a_rebind_closes_nothing() {
    let mut rig = Rebinding::new();
    let button = node_index(&rig.world, rig.canvas, "#button");
    let canvas_entity = rig.canvas;
    with_canvas_mut(&mut rig.world, canvas_entity, |world, state| {
        state.open_popup(
            world,
            button,
            acacia_ui_mount::popup::UIPopupAnchor::Point([0.0, 0.0]),
            BELOW,
            acacia_ui_mount::popup::UIPopupBehavior::menu(),
        );
    });
    settle_documents(&mut rig.world);
    acacia_ui_mount::systems::popup::ui_popup_placement_system(&mut rig.world);
    rig.listen();

    assert_eq!(rig.frame(&[key("Escape", true)]), []);
    assert_eq!(rig.frame(&[key("Escape", false)]), []);
    assert!(canvas(&rig.world, rig.canvas).popups.is_open(button));

    rig.frame(&[key("Escape", true)]);
    assert!(!canvas(&rig.world, rig.canvas).popups.is_open(button));
}

#[test]
fn a_captured_mouse_button_presses_nothing_until_it_is_pressed_again() {
    let mut rig = Rebinding::new();
    rig.frame(&[pointer_at(ON_BUTTON)]);
    rig.listen();

    assert_eq!(rig.frame(&[button(true)]), []);
    assert_eq!(rig.frame(&[]), [], "the button is held");
    assert_eq!(rig.frame(&[button(false)]), []);

    let pressed = rig.frame(&[button(true)]);
    assert!(
        pressed.contains(&(UIEventId::Press, UIEventPhase::Start)),
        "{pressed:?}"
    );
    let released = rig.frame(&[button(false)]);
    assert!(
        released.contains(&(UIEventId::Click, UIEventPhase::End)),
        "{released:?}"
    );
}

#[test]
fn a_press_after_the_captured_one_in_the_same_frame_is_seen() {
    let mut rig = Rebinding::new();
    rig.listen();
    let twice = [
        key_text("w"),
        key("KeyW", true),
        key("KeyW", false),
        key_text("w"),
        key("KeyW", true),
    ];
    assert_eq!(rig.frame(&twice), [KEY_DOWN]);
    assert_eq!(rig.frame(&[key("KeyW", false)]), [KEY_UP]);
    assert_eq!(rig.typed(), "w");
}

#[test]
fn a_captured_key_that_loses_the_window_cancels_nothing() {
    let mut rig = Rebinding::new();
    rig.listen();
    assert_eq!(rig.frame(&[key("KeyW", true)]), []);
    assert_eq!(rig.frame(&[WindowEventKind::Focused(false)]), []);
}

/// The feed of one window frame in which `events` arrived.
fn feed(events: &[WindowEventKind]) -> WindowFeedFrame {
    let mut world = World::new();
    let mut frames = WindowInputFrames::default();
    for kind in events {
        frames.ingest(&WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: kind.clone(),
        });
    }
    world.insert_resource(frames);
    acacia_window::sync_window_input_feed(&mut world);
    world.resource::<WindowFramesFeed>().windows[0].clone()
}

fn pressed(path: &str) -> UICapturedControls {
    let mut captured = UICapturedControls::default();
    captured.pressed.insert(path.to_owned());
    captured
}

#[test]
fn the_keys_around_a_captured_one_keep_their_text_and_order() {
    let win = feed(&[
        key_text("a"),
        key("KeyA", true),
        key_text("b"),
        key("KeyB", true),
        key("F5", true),
        key_text("c"),
        key("KeyC", true),
        key("KeyB", false),
    ]);

    let hidden = without_captured_controls(&win, &pressed("Keyboard/KeyB"), &InputState::new());
    let texts = |win: &WindowFeedFrame| {
        win.key_presses
            .iter()
            .map(|press| (press.control_path.clone(), press.text_before))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        texts(&hidden),
        [
            ("Keyboard/KeyA".to_owned(), 1),
            ("Keyboard/F5".to_owned(), 1),
            ("Keyboard/KeyC".to_owned(), 2)
        ]
    );
    assert_eq!(
        hidden.text_events,
        [FeedTextEvent::KeyText("a".into()), FeedTextEvent::KeyText("c".into())]
    );
    assert_eq!(hidden.text_pointer_sequences.len(), 2);

    let silent = without_captured_controls(&win, &pressed("Keyboard/F5"), &InputState::new());
    assert_eq!(silent.text_events, win.text_events, "a key without text takes none");
}

#[test]
fn a_captured_modifier_modifies_nothing_while_the_other_side_is_up() {
    let win = feed(&[key("ShiftLeft", true), key("KeyA", true), key("ControlLeft", true)]);
    let captured = pressed("Keyboard/ShiftLeft");

    let hidden = without_captured_controls(&win, &captured, &InputState::new());
    let letter = &hidden.key_presses[0];
    assert_eq!(letter.control_path, "Keyboard/KeyA");
    assert!(!letter.modifiers.shift);
    assert!(!hidden.keyboard_modifiers.shift && !hidden.current_modifiers.shift);
    assert!(hidden.current_modifiers.control, "only the captured key is hidden");

    let mut input = InputState::new();
    let other = acacia_input::ControlId(input.interner.intern("Keyboard/ShiftRight"));
    input.raw_state.keyboard.held.insert(other);
    let both = without_captured_controls(&win, &captured, &input);
    assert!(both.key_presses[0].modifiers.shift && both.current_modifiers.shift);
}

#[test]
fn a_captured_button_is_held_in_no_sample() {
    let mut win = feed(&[
        pointer_at([1.0, 1.0]),
        button(true),
        pointer_at([5.0, 5.0]),
        WindowEventKind::PointerButton {
            pointer: PointerId::MOUSE,
            kind: PointerKind::Mouse,
            button: PointerButton::Right,
            pressed: true,
        },
    ]);
    let hidden = without_captured_controls(&win, &pressed("Mouse/LeftButton"), &InputState::new());
    let mouse = &hidden.pointers[0];
    assert_eq!(mouse.transitions.len(), 1);
    assert_eq!(mouse.transitions[0].sample.buttons_mask, 0x02);
    assert_eq!(mouse.sample.buttons_mask, 0x02);
    assert_eq!(mouse.sample.position, [5.0, 5.0], "the pointer goes on moving");

    win.pointers[0].transitions.clear();
    win.pointers[0].frame_start = win.pointers[0].sample;
    win.pointers[0].frame_start.buttons_mask = 0x01;
    win.pointers[0].sample.buttons_mask = 0x01;
    let mut captured = UICapturedControls::default();
    captured.held.insert("Mouse/LeftButton".to_owned());
    let hidden = without_captured_controls(&win, &captured, &InputState::new());
    let mouse = &hidden.pointers[0];
    assert_eq!((mouse.frame_start.buttons_mask, mouse.sample.buttons_mask), (0, 0));
    assert_eq!((mouse.frame_start.pressure, mouse.sample.pressure), (0.0, 0.0));
}
