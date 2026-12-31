use std::cell::RefCell;
use std::ffi::CString;
use std::rc::Rc;
use std::sync::mpsc::Receiver;

use super::report::Transport;
use super::worker::{HidBackend, HidHandle, HidInterface};
use super::*;

pub(super) const SONY: u16 = 0x054C;
pub(super) const DUALSENSE: u16 = 0x0CE6;
pub(super) const DUALSHOCK4: u16 = 0x09CC;

/// What a `FakeBackend` was asked, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum HidCall {
    List(u16, u16),
    Open(String),
    Write(String, Vec<u8>),
}

/// HID devices that exist only in the test: the interfaces it lists, the
/// paths that refuse to open and the paths whose device takes no report.
#[derive(Default)]
pub(super) struct FakeBackend {
    pub(super) interfaces: Vec<HidInterface>,
    pub(super) refused: Vec<&'static str>,
    pub(super) gone: Rc<RefCell<Vec<&'static str>>>,
    pub(super) calls: Rc<RefCell<Vec<HidCall>>>,
}

pub(super) struct FakeHandle {
    path: String,
    gone: Rc<RefCell<Vec<&'static str>>>,
    calls: Rc<RefCell<Vec<HidCall>>>,
}

impl HidBackend for FakeBackend {
    type Handle = FakeHandle;

    fn interfaces(&mut self, vendor: u16, product: u16) -> Vec<HidInterface> {
        self.calls.borrow_mut().push(HidCall::List(vendor, product));
        self.interfaces.clone()
    }

    fn open(&mut self, interface: &HidInterface) -> Option<FakeHandle> {
        let path = interface.path.to_str().unwrap().to_owned();
        self.calls.borrow_mut().push(HidCall::Open(path.clone()));
        (!self.refused.contains(&path.as_str())).then(|| FakeHandle {
            path,
            gone: self.gone.clone(),
            calls: self.calls.clone(),
        })
    }
}

impl HidHandle for FakeHandle {
    fn write(&mut self, report: &[u8]) -> bool {
        self.calls
            .borrow_mut()
            .push(HidCall::Write(self.path.clone(), report.to_vec()));
        !self.gone.borrow().contains(&self.path.as_str())
    }
}

pub(super) fn gamepad(path: &str, transport: Transport) -> HidInterface {
    HidInterface {
        path: CString::new(path).unwrap(),
        usage_page: 0x01,
        usage: 0x05,
        transport: Some(transport),
    }
}

pub(super) fn take_calls(calls: &Rc<RefCell<Vec<HidCall>>>) -> Vec<HidCall> {
    std::mem::take(&mut *calls.borrow_mut())
}

const PAD: InputDeviceId = InputDeviceId(100);
const OTHER: InputDeviceId = InputDeviceId(101);

/// The frame side with its commands kept for the test, and no thread.
fn haptics() -> (HidHaptics, Receiver<Command>) {
    let (commands, received) = channel();
    let haptics = HidHaptics {
        pads: HashMap::default(),
        link: Link::Open { commands, thread: None },
    };
    (haptics, received)
}

fn sent(received: &Receiver<Command>) -> Vec<Command> {
    received.try_iter().collect()
}

fn resistance() -> InputTriggerEffect {
    InputTriggerEffect::Resistance {
        start: 0.5,
        strength: 0.5,
    }
}

#[test]
fn only_a_pad_of_a_known_family_is_connected() {
    let (mut haptics, received) = haptics();
    haptics.connect(PAD, SONY, DUALSENSE);
    haptics.connect(OTHER, 0x045E, 0x0B13);
    assert_eq!(
        sent(&received),
        [Command::Connect {
            device: PAD,
            family: PadFamily::DualSense,
            vendor: SONY,
            product: DUALSENSE,
        }]
    );
    assert!(!haptics.set_light_bar_color(OTHER, Color::new(1.0, 1.0, 1.0, 1.0)));
    assert!(!haptics.set_trigger_effect(OTHER, GamepadTrigger::Left, resistance()));
    haptics.stop(OTHER);
    haptics.disconnect(OTHER);
    assert!(sent(&received).is_empty(), "a pad of no known family gets no command");

    haptics.disconnect(PAD);
    assert_eq!(sent(&received), [Command::Disconnect(PAD)]);
    assert!(!haptics.set_light_bar_color(PAD, Color::new(1.0, 1.0, 1.0, 1.0)));
    haptics.disconnect(PAD);
    assert!(sent(&received).is_empty());
}

#[test]
fn each_request_sends_the_pads_whole_output_and_only_when_it_changes() {
    let (mut haptics, received) = haptics();
    haptics.connect(PAD, SONY, DUALSENSE);
    sent(&received);

    assert!(haptics.set_trigger_effect(PAD, GamepadTrigger::Right, resistance()));
    let right = PadOutput {
        triggers: Some([InputTriggerEffect::Off, resistance()]),
        light_bar: None,
    };
    assert_eq!(sent(&received), [Command::Output(PAD, right)]);
    assert!(haptics.set_trigger_effect(PAD, GamepadTrigger::Right, resistance()));
    assert!(
        sent(&received).is_empty(),
        "an output the pad already has is not sent again"
    );

    assert!(haptics.set_light_bar_color(PAD, Color::new(2.0, 0.5, -1.0, 0.0)));
    let lit = PadOutput {
        light_bar: Some([255, 128, 0]),
        ..right
    };
    assert_eq!(sent(&received), [Command::Output(PAD, lit)]);
    assert!(haptics.set_trigger_effect(PAD, GamepadTrigger::Left, resistance()));
    let both = PadOutput {
        triggers: Some([resistance(); 2]),
        ..lit
    };
    assert_eq!(sent(&received), [Command::Output(PAD, both)]);

    haptics.stop(PAD);
    let stopped = PadOutput {
        triggers: Some([InputTriggerEffect::Off; 2]),
        ..lit
    };
    assert_eq!(
        sent(&received),
        [Command::Output(PAD, stopped)],
        "a stop keeps the light bar"
    );
    haptics.stop(PAD);
    assert!(sent(&received).is_empty());
}

#[test]
fn a_stop_leaves_triggers_that_were_never_set_untouched() {
    let (mut haptics, received) = haptics();
    haptics.connect(PAD, SONY, DUALSENSE);
    sent(&received);
    haptics.stop(PAD);
    assert!(sent(&received).is_empty());
    assert_eq!(haptics.pads[&PAD].output, PadOutput::default());
}

#[test]
fn a_dualshock4_has_a_light_bar_and_no_trigger_effects() {
    let (mut haptics, received) = haptics();
    haptics.connect(PAD, SONY, DUALSHOCK4);
    sent(&received);
    assert!(!haptics.set_trigger_effect(PAD, GamepadTrigger::Left, resistance()));
    assert!(sent(&received).is_empty());
    assert!(haptics.set_light_bar_color(PAD, Color::new(0.0, 0.0, 1.0, 1.0)));
    assert_eq!(
        sent(&received),
        [Command::Output(
            PAD,
            PadOutput {
                triggers: None,
                light_bar: Some([0, 0, 255]),
            }
        )]
    );
}

#[test]
fn nothing_runs_until_a_supported_pad_comes() {
    let mut haptics = HidHaptics::new();
    haptics.connect(PAD, 0x045E, 0x0B13);
    assert!(!haptics.set_light_bar_color(PAD, Color::new(1.0, 1.0, 1.0, 1.0)));
    haptics.stop(PAD);
    haptics.disconnect(PAD);
    assert!(matches!(haptics.link, Link::Idle));
}

#[test]
fn dropping_the_haptics_waits_for_the_worker_to_end() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let (commands, received) = channel::<Command>();
    let ended = Arc::new(AtomicBool::new(false));
    let thread = std::thread::spawn({
        let ended = ended.clone();
        move || {
            while received.recv().is_ok() {}
            std::thread::sleep(std::time::Duration::from_millis(50));
            ended.store(true, Ordering::SeqCst);
        }
    });
    let haptics = HidHaptics {
        pads: HashMap::default(),
        link: Link::Open {
            commands,
            thread: Some(thread),
        },
    };
    assert!(
        !ended.load(Ordering::SeqCst),
        "the worker runs while its commands can come"
    );
    drop(haptics);
    assert!(ended.load(Ordering::SeqCst));
}

/// Requests made through the input state, as a script makes them, reach the
/// pad as the bytes of its report.
#[cfg(feature = "action-maps")]
#[test]
fn script_requests_reach_a_dualsense_as_report_bytes() {
    use super::super::tests::PadProvider;
    let (haptics, received) = haptics();
    let mut provider = PadProvider::new(Some(Box::new(haptics)));
    let pad = provider.connect(7, Some((SONY, DUALSENSE)));
    let mut input = crate::engine::InputState::new();
    input.set_provider(Box::new(provider));
    let user = input.primary_user();
    input.pair(user, pad).unwrap();
    let backend = FakeBackend {
        interfaces: vec![gamepad("usb-1", Transport::Usb)],
        ..Default::default()
    };
    let calls = backend.calls.clone();
    let mut worker = Worker::new(backend, true);
    let pump = |worker: &mut Worker<FakeBackend>| {
        for command in received.try_iter() {
            worker.apply(command);
        }
        worker.flush();
        take_calls(&calls)
    };
    assert_eq!(
        pump(&mut worker),
        [HidCall::List(SONY, DUALSENSE), HidCall::Open("usb-1".to_owned())]
    );

    input
        .set_trigger_effect(
            user,
            GamepadTrigger::Right,
            InputTriggerEffect::Weapon {
                start: 0.25,
                end: 0.75,
                strength: 1.0,
            },
        )
        .unwrap();
    input.set_light_bar_color(user, Color::new(0.0, 0.5, 1.0, 1.0)).unwrap();
    let mut expected = vec![0u8; 63];
    expected[..3].copy_from_slice(&[0x02, 0x0C, 0x04]);
    expected[11..15].copy_from_slice(&[0x25, 0x84, 0x00, 0x07]);
    expected[22] = 0x05;
    expected[45..48].copy_from_slice(&[0x00, 0x80, 0xFF]);
    assert_eq!(
        pump(&mut worker),
        [HidCall::Write("usb-1".to_owned(), expected.clone())]
    );

    input.stop_rumble(user).unwrap();
    expected[11..15].copy_from_slice(&[0x05, 0, 0, 0]);
    assert_eq!(pump(&mut worker), [HidCall::Write("usb-1".to_owned(), expected)]);
}
