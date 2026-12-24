//! The on-screen keyboard a game's text session opens while the player is on
//! a controller: what the session reads while the player types, what Done and
//! Cancel hand it, and when the keyboard stays closed.

use std::sync::{Arc, Mutex};

use acacia_input::engine::InputState;
use acacia_input::provider::{ControlInfo, InputDeviceDescription, InputProvider};
use acacia_input::types::InputControlBindingKind;
use acacia_input::{Input, InputDeviceId, InputValue, QueuedInputEvent, TextInputOptions, TextInputSession};
use acacia_input_core::raw::TextInputPurpose;
use acacia_window::WindowInputFrames;

use super::*;

const PAGE: &str = r#"<!DOCTYPE html><html><head><style>
    html, body { margin: 0; padding: 0; width: 960px; height: 540px; }
    #hud { width: 400px; height: 200px; padding-bottom: env(keyboard-inset-bottom, 0px); }
    button, input { width: 200px; height: 30px; }
</style></head><body><div id="hud"><button id="play">Play</button><input id="name"></div></body></html>"#;

type Queue = Arc<Mutex<Vec<QueuedInputEvent>>>;

struct PadProvider {
    devices: Vec<InputDeviceDescription>,
    queue: Queue,
}

impl InputProvider for PadProvider {
    fn poll(
        &mut self,
        events: &mut Vec<acacia_input::RawInputEvent>,
        _text_events: &mut Vec<acacia_input::raw::TextInputEvent>,
        controls: &mut acacia_input::ControlPathInterner,
    ) {
        let mut queued = self.queue.lock().unwrap();
        events.extend(queued.drain(..).map(|event| event.intern(controls)));
    }
    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }
    fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
    fn stop_haptics(&mut self, _: InputDeviceId) {}
}

const PAD: InputDeviceId = InputDeviceId(2);
const KEYBOARD: InputDeviceId = InputDeviceId(3);

/// The page with `#play` focused. When `on_pad`, a gamepad is connected and
/// listed before a keyboard, as the gilrs provider registers first, so the
/// player is on the gamepad until a key is pressed; otherwise nothing is
/// connected and the player is on keyboard and mouse.
fn page(on_pad: bool) -> (World, Entity, Queue) {
    let (mut world, base) = input_canvas(PAGE, 960, 540);
    world.insert_resource(UIOnScreenKeyboard::default());
    let queue = Queue::default();
    let mut input = InputState::new();
    if on_pad {
        input.set_provider(Box::new(PadProvider {
            devices: vec![
                InputDeviceDescription {
                    id: PAD,
                    layout: "Gamepad".into(),
                    name: "Gamepad".to_owned(),
                    platform_user: None,
                    controls: vec![
                        ControlInfo::new("DpadRight", InputControlBindingKind::Button),
                        ControlInfo::new("South", InputControlBindingKind::Button),
                        ControlInfo::new("East", InputControlBindingKind::Button),
                    ],
                },
                InputDeviceDescription {
                    id: KEYBOARD,
                    layout: "Keyboard".into(),
                    name: "Keyboard".to_owned(),
                    platform_user: None,
                    controls: vec![ControlInfo::new("KeyA", InputControlBindingKind::Button)],
                },
            ],
            queue: Arc::clone(&queue),
        }));
    }
    input.enable_ui_actions();
    world.insert_resource(input.into_input());
    focus(&mut world, base, "#play");
    (world, base, queue)
}

fn focus(world: &mut World, base: Entity, selector: &str) {
    let node = node_index(world, base, selector);
    with_canvas_mut(world, base, |world, state| {
        acacia_ui_mount::try_presentation_focus(world, state, None, base, node).unwrap();
    });
}

/// Route a frame in which `device`'s button `control` goes down or up.
fn device_button(world: &mut World, queue: &Queue, device: InputDeviceId, control: &'static str, pressed: bool) {
    world.resource_mut::<WindowInputFrames>().begin_frame();
    queue.lock().unwrap().push(QueuedInputEvent {
        device_id: device,
        control_path: control.into(),
        value: InputValue::Bool(pressed),
    });
    step_ui_input(world);
}

/// Route a frame in which the gamepad button `control` goes down or up.
fn button(world: &mut World, queue: &Queue, control: &'static str, pressed: bool) {
    device_button(world, queue, PAD, control, pressed);
}

/// Press and release a gamepad button, a frame each.
fn press(world: &mut World, queue: &Queue, control: &'static str) {
    button(world, queue, control, true);
    button(world, queue, control, false);
}

fn begin(world: &mut World) -> TextInputSession {
    world
        .resource_mut::<Input>()
        .begin_text_input(TextInputOptions::default())
        .unwrap()
}

fn open(world: &World) -> bool {
    world.resource::<UIOnScreenKeyboard>().is_open_on(PRIMARY_WINDOW_ID)
}

fn for_game(world: &World) -> bool {
    world.resource::<UIOnScreenKeyboard>().types_for_game(PRIMARY_WINDOW_ID)
}

/// What `session` reads: its composition and the text committed this frame.
fn reads(world: &World, session: TextInputSession) -> (String, String) {
    let input = world.resource::<Input>();
    (
        session.composition(&input).to_owned(),
        session.committed_this_frame(&input).to_owned(),
    )
}

/// Whether `session` reads the text as submitted and as cancelled this frame.
fn ends(world: &World, session: TextInputSession) -> (bool, bool) {
    let input = world.resource::<Input>();
    (
        session.submitted_this_frame(&input),
        session.cancelled_this_frame(&input),
    )
}

fn inset(world: &World) -> f32 {
    world.resource::<WindowState>().keyboard_inset_bottom
}

#[test]
fn a_session_on_a_controller_shows_the_keyboard_until_it_ends() {
    let (mut world, base, queue) = page(true);
    let play = node_index(&world, base, "#play");
    let session = begin(&mut world);
    step_ui_input(&mut world);
    assert!(
        open(&world) && for_game(&world),
        "the session opens the keyboard for the game"
    );
    assert_eq!(inset(&world), crate::osk::OSK_KEYBOARD_INSET_HEIGHT);
    assert_eq!(focused(&world, base), None, "the keyboard takes focus from the page");

    press(&mut world, &queue, "Gamepad/DpadRight");
    press(&mut world, &queue, "Gamepad/South");
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:@");
    assert_eq!(
        world.resource::<UIOnScreenKeyboard>().active_draft(PRIMARY_WINDOW_ID),
        Some("w@")
    );
    assert_eq!(
        reads(&world, session),
        ("w@".to_owned(), String::new()),
        "the draft is composing"
    );
    assert_eq!(ends(&world, session), (false, false));

    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "done");
    assert!(!open(&world));
    assert_eq!(
        reads(&world, session),
        (String::new(), "w@".to_owned()),
        "Done commits the draft"
    );
    assert_eq!(ends(&world, session), (true, false), "and submits it in that frame");
    assert_eq!(inset(&world), 0.0);
    assert_eq!(
        focused(&world, base),
        Some(play),
        "closing gives the page its focus back"
    );

    step_ui_input(&mut world);
    assert!(
        !open(&world),
        "the session the player closed the keyboard on does not open it again"
    );
    assert_eq!(reads(&world, session), (String::new(), String::new()));
    assert_eq!(ends(&world, session), (false, false));
    assert!(
        session.is_active(&world.resource::<Input>()),
        "Done leaves the session open"
    );

    session.end(&mut world.resource_mut::<Input>());
    let next = begin(&mut world);
    step_ui_input(&mut world);
    assert!(open(&world) && for_game(&world), "the next session opens it again");

    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:x");
    next.end(&mut world.resource_mut::<Input>());
    step_ui_input(&mut world);
    assert!(!open(&world), "the last session ending closes the keyboard");
    assert_eq!(reads(&world, next), (String::new(), String::new()));
    {
        let input = world.resource::<Input>();
        let keyboard = &InputState::of(&input).raw_state.keyboard;
        assert_eq!(keyboard.composition().preedit, "", "and drops its draft unsent");
        assert!(
            !keyboard.submitted_this_frame() && !keyboard.cancelled_this_frame(),
            "neither submitted nor cancelled by the player"
        );
    }
    assert_eq!(inset(&world), 0.0);
    assert_eq!(focused(&world, base), Some(play));
}

#[test]
fn a_csharp_session_shows_the_same_keyboard() {
    const CSHARP_SESSION: u64 = 7;
    let (mut world, _, _) = page(true);
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .begin_text_session(CSHARP_SESSION, TextInputOptions::default())
        .unwrap();
    step_ui_input(&mut world);
    assert!(open(&world) && for_game(&world));

    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:k");
    let composition = |world: &World| {
        InputState::of(&world.resource::<Input>())
            .raw_state
            .keyboard
            .composition()
            .preedit
            .clone()
    };
    assert_eq!(composition(&world), "k", "the composition C# reads holds the draft");

    InputState::of_mut(&mut world.resource_mut::<Input>()).end_text_sessions(CSHARP_SESSION);
    step_ui_input(&mut world);
    assert!(!open(&world), "ending the script session's text sessions closes it");
    assert_eq!(composition(&world), "");
}

#[test]
fn cancel_closes_the_keyboard_and_commits_nothing() {
    let (mut world, _, queue) = page(true);
    let session = begin(&mut world);
    step_ui_input(&mut world);
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:w");
    assert_eq!(reads(&world, session), ("w".to_owned(), String::new()));
    button(&mut world, &queue, "Gamepad/East", true);
    assert!(!open(&world), "UI/Cancel closes the keyboard");
    assert_eq!(
        reads(&world, session),
        (String::new(), String::new()),
        "and drops the draft"
    );
    assert_eq!(ends(&world, session), (false, true), "the session reads the cancel");
    button(&mut world, &queue, "Gamepad/East", false);
    assert!(!open(&world), "cancelling closes it for the rest of the session");
    assert_eq!(ends(&world, session), (false, false), "for one frame");
    assert!(
        session.is_active(&world.resource::<Input>()),
        "the session itself stays open"
    );
}

#[test]
fn the_keyboard_stays_closed_off_a_controller() {
    let (mut world, _, _) = page(false);
    begin(&mut world);
    step_ui_input(&mut world);
    assert!(!open(&world), "a physical keyboard types for the session");
}

#[test]
fn a_keyboard_used_last_keeps_the_engine_keyboard_closed_beside_a_gamepad() {
    let (mut world, _, queue) = page(true);
    device_button(&mut world, &queue, KEYBOARD, "Keyboard/KeyA", true);
    device_button(&mut world, &queue, KEYBOARD, "Keyboard/KeyA", false);
    begin(&mut world);
    step_ui_input(&mut world);
    assert!(
        !open(&world),
        "the player types on the keyboard, though a gamepad is connected"
    );

    button(&mut world, &queue, "Gamepad/South", true);
    assert!(
        open(&world) && for_game(&world),
        "picking up the gamepad opens it for the session"
    );
}

#[test]
fn the_platforms_own_keyboard_keeps_the_engine_keyboard_closed() {
    let (mut world, _, _) = page(true);
    world.resource_mut::<WindowState>().native_touch_osk_active = true;
    begin(&mut world);
    step_ui_input(&mut world);
    assert!(!open(&world));

    world.resource_mut::<WindowState>().native_touch_osk_active = false;
    step_ui_input(&mut world);
    assert!(
        open(&world) && for_game(&world),
        "without it the session's keyboard shows"
    );
}

#[test]
fn a_focused_text_field_takes_the_text_before_the_session() {
    let (mut world, base, _) = page(true);
    focus(&mut world, base, "#name");
    begin(&mut world);
    step_ui_input(&mut world);
    assert!(
        !open(&world),
        "the field opens its own keyboard when the controller activates it"
    );

    focus(&mut world, base, "#play");
    step_ui_input(&mut world);
    assert!(
        open(&world) && for_game(&world),
        "once the field lets go, the session's keyboard shows"
    );
}

#[test]
fn a_sessions_purpose_picks_the_layout_and_hides_a_password() {
    let (mut world, _, _) = page(true);
    let begin_for = |world: &mut World, purpose: TextInputPurpose| {
        world
            .resource_mut::<Input>()
            .begin_text_input(TextInputOptions {
                purpose,
                ..TextInputOptions::default()
            })
            .unwrap()
    };
    let password = begin_for(&mut world, TextInputPurpose::Password);
    step_ui_input(&mut world);
    assert_eq!(
        world.resource::<UIOnScreenKeyboard>().active_purpose(PRIMARY_WINDOW_ID),
        Some(TextInputPurpose::Password),
        "the keyboard opens in the session's layout"
    );
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:a");
    crate::osk::invoke_key(&mut world, PRIMARY_WINDOW_ID, "char:b");
    let keyboard = world
        .resource::<UIOnScreenKeyboard>()
        .active_canvas(PRIMARY_WINDOW_ID)
        .unwrap();
    let draft = node_index(&world, keyboard, "#osk-draft");
    assert_eq!(
        canvas(&world, keyboard).direct_text_content(&world, draft).as_deref(),
        Some("**"),
        "and shows a password's draft hidden"
    );
    assert_eq!(
        reads(&world, password),
        ("ab".to_owned(), String::new()),
        "the session reads what was typed"
    );

    password.end(&mut world.resource_mut::<Input>());
    step_ui_input(&mut world);
    begin_for(&mut world, TextInputPurpose::Number);
    step_ui_input(&mut world);
    assert_eq!(
        world.resource::<UIOnScreenKeyboard>().active_purpose(PRIMARY_WINDOW_ID),
        Some(TextInputPurpose::Number),
        "the next session opens it in its own layout"
    );
}
