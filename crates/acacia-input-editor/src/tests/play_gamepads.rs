use std::rc::Rc;
use std::sync::{Arc, Mutex};

use super::*;
use acacia_editor::dock::controller::DockWindow;
use acacia_editor::play::PlayInput;
use acacia_editor::test_play_backend::{Backend, session};
use acacia_editor_host::editor_services::EditorServices;
use acacia_editor_host::editor_services::fixture::services_for_session;
use acacia_editor_host::input_focus::InputContext;

/// Gamepads a test holds in its hand: what they do is what the test queued.
/// A clone is the same pads; the one the editor reads sees the devices as
/// they were when it last polled, as a platform provider does.
#[derive(Clone, Default)]
struct Pad {
    state: Arc<Mutex<PadState>>,
    polled: Vec<acacia_input::provider::InputDeviceDescription>,
}

#[derive(Default)]
struct PadState {
    events: Vec<acacia_input::QueuedInputEvent>,
    devices: Vec<acacia_input::provider::InputDeviceDescription>,
}

impl Pad {
    /// The pad numbered `pad` is connected.
    fn connect(&self, pad: u32) {
        self.state
            .lock()
            .unwrap()
            .devices
            .push(acacia_input::provider::InputDeviceDescription {
                id: acacia_input::InputDeviceId(pad),
                layout: "Gamepad".into(),
                name: format!("Pad {pad}"),
                platform_user: None,
                controls: Vec::new(),
            });
    }

    fn disconnect(&self, pad: u32) {
        self.state.lock().unwrap().devices.retain(|device| device.id.0 != pad);
    }

    fn button(&self, pad: u32, button: &str, pressed: bool) {
        self.push(pad, button, InputValue::Button(pressed));
    }

    fn axis(&self, pad: u32, axis: &str, value: f32) {
        self.push(pad, axis, InputValue::Axis(value));
    }

    fn push(&self, pad: u32, control: &str, value: InputValue) {
        self.state.lock().unwrap().events.push(acacia_input::QueuedInputEvent {
            device_id: acacia_input::InputDeviceId(pad),
            control_path: format!("Gamepad/{control}").into(),
            value,
        });
    }
}

impl InputProvider for Pad {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        _text: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        let mut state = self.state.lock().unwrap();
        events.extend(state.events.drain(..).map(|event| event.intern(controls)));
        self.polled.clone_from(&state.devices);
    }

    fn devices(&self) -> &[acacia_input::provider::InputDeviceDescription] {
        &self.polled
    }

    fn set_haptics(&mut self, _device: acacia_input::InputDeviceId, _low: f32, _high: f32, _secs: f32) {}

    fn stop_haptics(&mut self, _device: acacia_input::InputDeviceId) {}
}

/// The gamepad inputs `inputs` recorded, in order.
fn gamepad_inputs(inputs: &Mutex<Vec<PlayInput>>) -> Vec<(u32, String, PlayGamepadValue)> {
    inputs
        .lock()
        .unwrap()
        .iter()
        .filter_map(|input| match input {
            PlayInput::Gamepad { pad, control, value } => Some((*pad, control.clone(), *value)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_pad_that_disconnects_lets_go_of_what_it_held_in_the_game() {
    crate::initialize_editor_registry();
    let backend = Backend::default();
    let inputs = backend.inputs();
    let mut session = session(backend);
    session.enter_play_mode().unwrap();
    let pad = Pad::default();
    pad.connect(100);
    pad.connect(101);
    let mut gamepads = PlayGamepads::new(Box::new(pad.clone()));
    pad.button(100, "South", true);
    pad.button(100, "East", true);
    pad.button(100, "East", false);
    pad.axis(100, "LeftStickY", 0.75);
    pad.axis(101, "RightStickX", 0.25);
    gamepads.forward(&mut session);
    inputs.lock().unwrap().clear();

    pad.disconnect(100);
    gamepads.forward(&mut session);
    let mut released = gamepad_inputs(&inputs);
    released.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(
        released,
        vec![
            (100, "LeftStickY".to_owned(), PlayGamepadValue::Axis(0.0)),
            (100, "South".to_owned(), PlayGamepadValue::Button(false)),
        ],
        "only what the pad that left still held is let go, and only on it"
    );
}

/// Services playing on a backend that records what it is sent, reading the
/// scripted pad 100. The services start their own play child, so the
/// recording backend goes in after them.
fn playing_with_a_pad() -> (Rc<EditorServices>, Pad, Arc<Mutex<Vec<PlayInput>>>) {
    crate::initialize_editor_registry();
    let services = services_for_session(session(Backend::default()));
    let backend = Backend::default();
    let inputs = backend.inputs();
    services.session().borrow_mut().install_play_backend(backend).unwrap();
    let pad = Pad::default();
    pad.connect(100);
    services.read_play_input(Box::new(PlayGamepads::new(Box::new(pad.clone()))));
    (services, pad, inputs)
}

#[test]
fn gamepad_button_reaches_the_child_while_the_game_view_is_unfocused() {
    let (services, pad, inputs) = playing_with_a_pad();
    let session = Rc::clone(services.session());

    pad.button(100, "South", true);
    services.forward_play_input();
    session.borrow_mut().enter_play_mode().unwrap();
    services.forward_play_input();
    assert!(
        gamepad_inputs(&inputs).is_empty(),
        "a press before Play is not kept for it"
    );

    let press = |held: bool| {
        pad.button(100, "South", held);
        services.forward_play_input();
        gamepad_inputs(&inputs).pop()
    };
    let south = |held| Some((100, "South".to_owned(), PlayGamepadValue::Button(held)));
    assert!(!session.borrow().play_viewport().focused);
    assert_eq!(press(false), south(false), "nothing holds the input");
    services.claim_input(DockWindow::Main, InputContext::Text);
    assert_eq!(press(true), south(true), "a text field holds the input");
    services.claim_input(DockWindow::Main, InputContext::Viewport);
    assert_eq!(press(false), south(false), "the Scene view holds the input");
    services.claim_input(DockWindow::Main, InputContext::Game);
    assert_eq!(press(true), south(true), "the Game View holds the input");

    pad.axis(100, "LeftStickX", -0.5);
    services.forward_play_input();
    assert_eq!(
        gamepad_inputs(&inputs).pop(),
        Some((100, "LeftStickX".to_owned(), PlayGamepadValue::Axis(-0.5)))
    );
    services.shutdown();
}

/// The editor has one Game View, so the one focused last is that one,
/// wherever it is docked: focus that moves to another window, or a window
/// that closes, leaves the pads with its game.
#[test]
fn gamepads_go_to_the_game_view_focused_last() {
    let (services, pad, inputs) = playing_with_a_pad();
    let session = Rc::clone(services.session());
    session.borrow_mut().enter_play_mode().unwrap();
    let floating = DockWindow::Floating("game".to_owned());
    services.claim_input(floating.clone(), InputContext::Game);
    assert!(session.borrow().play_viewport().focused);

    let press = |held: bool| {
        pad.button(100, "East", held);
        services.forward_play_input();
        gamepad_inputs(&inputs).pop()
    };
    let east = |held| Some((100, "East".to_owned(), PlayGamepadValue::Button(held)));
    services.claim_input(DockWindow::Main, InputContext::Viewport);
    assert!(!session.borrow().play_viewport().focused);
    assert_eq!(press(true), east(true), "focus moved to another window");
    services.claim_input(floating.clone(), InputContext::Game);
    services.clear_window_input(&floating);
    assert!(!session.borrow().play_viewport().focused);
    assert_eq!(press(false), east(false), "the Game View's window let go");
    services.shutdown();
}

#[test]
fn gamepad_inputs_buffered_while_resting_outside_play_do_not_replay_on_play_entry() {
    use acacia_editor_host::session_thread::SessionThread;
    use std::time::{Duration, Instant};

    crate::initialize_editor_registry();
    let pad = Pad::default();
    pad.connect(100);
    let pad_for_thread = pad.clone();
    let backend = Backend::default();
    let inputs = backend.inputs();
    let thread = SessionThread::spawn_services(move || {
        let services = services_for_session(session(Backend::default()));
        services.session().borrow_mut().install_play_backend(backend).unwrap();
        services.read_play_input(Box::new(PlayGamepads::new(Box::new(pad_for_thread))));
        Ok(Rc::try_unwrap(services).unwrap_or_else(|_| unreachable!("unique services")))
    })
    .expect("spawn session thread");
    let handle = thread.handle();
    handle.run_frames(Duration::from_millis(5), std::task::Waker::noop().clone());
    handle.with_session(|_| ()).unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut rev = handle.revision();
    let mut quiet_since = Instant::now();
    while quiet_since.elapsed() < Duration::from_millis(60) {
        assert!(Instant::now() < deadline, "session thread did not settle to rest");
        std::thread::sleep(Duration::from_millis(5));
        let now_rev = handle.revision();
        if now_rev != rev {
            rev = now_rev;
            quiet_since = Instant::now();
        }
    }
    let settled_version = handle.version();

    pad.button(100, "South", true);
    pad.axis(100, "LeftStickX", 0.75);
    std::thread::sleep(Duration::from_millis(40));
    assert_eq!(
        handle.version(),
        settled_version,
        "session remained parked with no timer due"
    );
    assert!(gamepad_inputs(&inputs).is_empty());

    handle
        .with_session(|session| session.enter_play_mode().unwrap())
        .unwrap();
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(
        gamepad_inputs(&inputs),
        Vec::new(),
        "gamepad events buffered at rest outside Play replayed into Play"
    );

    pad.button(100, "North", true);
    let deadline = Instant::now() + Duration::from_secs(5);
    while gamepad_inputs(&inputs).is_empty() {
        assert!(Instant::now() < deadline, "live Play gamepad press never arrived");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        gamepad_inputs(&inputs),
        vec![(100, "North".to_owned(), PlayGamepadValue::Button(true))]
    );
    thread.stop().unwrap();
}
