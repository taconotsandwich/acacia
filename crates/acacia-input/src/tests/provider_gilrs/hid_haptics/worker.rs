use std::sync::mpsc::{Sender, channel};

use super::super::tests::{DUALSENSE, DUALSHOCK4, FakeBackend, HidCall, SONY, gamepad, take_calls};
use super::*;

const PAD: InputDeviceId = InputDeviceId(100);
const OTHER: InputDeviceId = InputDeviceId(101);

fn connect(device: InputDeviceId, family: PadFamily) -> Command {
    Command::Connect {
        device,
        family,
        vendor: SONY,
        product: match family {
            PadFamily::DualSense => DUALSENSE,
            PadFamily::DualShock4 => DUALSHOCK4,
        },
    }
}

fn light(color: [u8; 3]) -> PadOutput {
    PadOutput {
        triggers: None,
        light_bar: Some(color),
    }
}

fn open(path: &str) -> HidCall {
    HidCall::Open(path.to_owned())
}

/// The path and the light bar colour of each write to a DualSense on USB.
fn usb_lights(calls: Vec<HidCall>) -> Vec<(String, [u8; 3])> {
    calls
        .into_iter()
        .map(|call| match call {
            HidCall::Write(path, report) => (path, [report[45], report[46], report[47]]),
            other => panic!("expected only writes, got {other:?}"),
        })
        .collect()
}

#[test]
fn a_pad_gets_the_gamepad_interface_and_no_other() {
    let mut touchpad = gamepad("usb-mouse", Transport::Usb);
    touchpad.usage = 0x02;
    let mut vendor_page = gamepad("usb-vendor", Transport::Usb);
    vendor_page.usage_page = 0xFF00;
    let backend = FakeBackend {
        interfaces: vec![touchpad, vendor_page, gamepad("usb-pad", Transport::Usb)],
        ..Default::default()
    };
    let calls = backend.calls.clone();
    let mut worker = Worker::new(backend, true);

    worker.apply(connect(PAD, PadFamily::DualSense));
    assert_eq!(take_calls(&calls), [HidCall::List(SONY, DUALSENSE), open("usb-pad")]);
    worker.flush();
    assert!(
        take_calls(&calls).is_empty(),
        "a pad nothing was asked of is sent nothing"
    );
}

#[test]
fn a_device_with_no_gamepad_interface_is_never_opened_or_written() {
    let mut keyboard = gamepad("usb-keys", Transport::Usb);
    keyboard.usage = 0x06;
    let backend = FakeBackend {
        interfaces: vec![keyboard],
        ..Default::default()
    };
    let calls = backend.calls.clone();
    let mut worker = Worker::new(backend, true);

    worker.apply(connect(PAD, PadFamily::DualSense));
    worker.apply(Command::Output(PAD, light([1, 2, 3])));
    worker.flush();
    worker.release();
    assert_eq!(take_calls(&calls), [HidCall::List(SONY, DUALSENSE)]);
    assert!(worker.pads.is_empty());
}

#[test]
fn two_pads_of_one_model_get_one_interface_each() {
    let backend = FakeBackend {
        interfaces: vec![gamepad("usb-a", Transport::Usb), gamepad("usb-b", Transport::Usb)],
        ..Default::default()
    };
    let calls = backend.calls.clone();
    let mut worker = Worker::new(backend, true);

    worker.apply(connect(PAD, PadFamily::DualSense));
    worker.apply(connect(OTHER, PadFamily::DualSense));
    worker.apply(Command::Output(OTHER, light([9, 9, 9])));
    worker.apply(Command::Output(PAD, light([1, 1, 1])));
    worker.flush();
    let calls_made = take_calls(&calls);
    assert_eq!(
        calls_made[..4],
        [
            HidCall::List(SONY, DUALSENSE),
            open("usb-a"),
            HidCall::List(SONY, DUALSENSE),
            open("usb-b")
        ]
    );
    assert_eq!(
        usb_lights(calls_made[4..].to_vec()),
        [("usb-a".to_owned(), [1, 1, 1]), ("usb-b".to_owned(), [9, 9, 9])]
    );

    worker.apply(connect(PAD, PadFamily::DualSense));
    assert_eq!(
        take_calls(&calls),
        [HidCall::List(SONY, DUALSENSE), open("usb-a")],
        "a pad that comes again gives up the interface it held"
    );
    assert_eq!(worker.pads.len(), 2);

    worker.apply(Command::Disconnect(OTHER));
    worker.apply(Command::Output(OTHER, light([5, 5, 5])));
    worker.flush();
    assert!(take_calls(&calls).is_empty(), "a pad that went is written no more");
    assert_eq!(worker.pads.len(), 1);
}

#[test]
fn a_pad_another_program_holds_is_left_alone_and_not_tried_again() {
    let backend = FakeBackend {
        interfaces: vec![gamepad("usb-held", Transport::Usb), gamepad("usb-free", Transport::Usb)],
        refused: vec!["usb-held"],
        ..Default::default()
    };
    let calls = backend.calls.clone();
    let mut worker = Worker::new(backend, true);

    worker.apply(connect(PAD, PadFamily::DualSense));
    assert_eq!(take_calls(&calls), [HidCall::List(SONY, DUALSENSE), open("usb-held")]);
    for color in [[1, 1, 1], [2, 2, 2]] {
        worker.apply(Command::Output(PAD, light(color)));
        worker.flush();
    }
    worker.release();
    assert!(take_calls(&calls).is_empty(), "no write and no second open");

    worker.apply(connect(OTHER, PadFamily::DualSense));
    assert_eq!(
        take_calls(&calls),
        [HidCall::List(SONY, DUALSENSE), open("usb-free")],
        "the held interface stays the first pad's, so the next pad gets its own"
    );
}

#[test]
fn a_bluetooth_pad_is_opened_only_where_bluetooth_reports_are_allowed() {
    for (allowed, transport, expect_open) in [
        (false, Some(Transport::Bluetooth), false),
        (true, Some(Transport::Bluetooth), true),
        (false, Some(Transport::Usb), true),
        (true, None, false),
    ] {
        let mut interface = gamepad("pad", Transport::Usb);
        interface.transport = transport;
        let backend = FakeBackend {
            interfaces: vec![interface],
            ..Default::default()
        };
        let calls = backend.calls.clone();
        let mut worker = Worker::new(backend, allowed);
        worker.apply(connect(PAD, PadFamily::DualShock4));
        worker.apply(Command::Output(PAD, light([1, 2, 3])));
        worker.flush();
        let calls = take_calls(&calls);
        assert_eq!(calls.contains(&open("pad")), expect_open, "{allowed} {transport:?}");
        assert_eq!(calls.len(), if expect_open { 3 } else { 1 }, "{allowed} {transport:?}");
        assert_eq!(worker.pads.len(), 1, "the pad keeps its interface from the next pad");
    }
}

#[test]
fn a_flush_writes_only_what_changed_since_the_last_one() {
    let backend = FakeBackend {
        interfaces: vec![gamepad("usb-a", Transport::Usb)],
        ..Default::default()
    };
    let calls = backend.calls.clone();
    let mut worker = Worker::new(backend, true);
    worker.apply(connect(PAD, PadFamily::DualSense));
    take_calls(&calls);

    worker.apply(Command::Output(PAD, light([1, 1, 1])));
    worker.apply(Command::Output(PAD, light([2, 2, 2])));
    worker.flush();
    assert_eq!(usb_lights(take_calls(&calls)), [("usb-a".to_owned(), [2, 2, 2])]);
    worker.flush();
    worker.apply(Command::Output(PAD, light([2, 2, 2])));
    worker.flush();
    assert!(take_calls(&calls).is_empty());
    worker.apply(Command::Output(PAD, PadOutput::default()));
    worker.flush();
    assert!(
        take_calls(&calls).is_empty(),
        "outputs that fill no report write nothing"
    );
    worker.apply(Command::Output(PAD, light([2, 2, 2])));
    worker.flush();
    assert_eq!(usb_lights(take_calls(&calls)), [("usb-a".to_owned(), [2, 2, 2])]);
}

#[test]
fn bluetooth_reports_are_numbered_in_turn_and_wrap_after_sixteen() {
    let backend = FakeBackend {
        interfaces: vec![gamepad("bt", Transport::Bluetooth)],
        ..Default::default()
    };
    let calls = backend.calls.clone();
    let mut worker = Worker::new(backend, true);
    worker.apply(connect(PAD, PadFamily::DualSense));
    take_calls(&calls);

    let mut numbers = Vec::new();
    for step in 0..18u8 {
        worker.apply(Command::Output(PAD, light([step, 0, 0])));
        worker.flush();
        let [HidCall::Write(_, report)] = &take_calls(&calls)[..] else {
            panic!("one report per flush");
        };
        assert_eq!(report.len(), 78);
        numbers.push(report[1] >> 4);
    }
    assert_eq!(numbers, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0, 1]);
}

#[test]
fn a_pad_that_takes_no_report_is_closed() {
    let backend = FakeBackend {
        interfaces: vec![gamepad("usb-a", Transport::Usb), gamepad("usb-b", Transport::Usb)],
        ..Default::default()
    };
    let (calls, gone) = (backend.calls.clone(), backend.gone.clone());
    let mut worker = Worker::new(backend, true);
    worker.apply(connect(PAD, PadFamily::DualSense));
    worker.apply(connect(OTHER, PadFamily::DualSense));
    take_calls(&calls);

    gone.borrow_mut().push("usb-a");
    worker.apply(Command::Output(PAD, light([1, 1, 1])));
    worker.apply(Command::Output(OTHER, light([2, 2, 2])));
    worker.flush();
    assert_eq!(
        usb_lights(take_calls(&calls)),
        [("usb-a".to_owned(), [1, 1, 1]), ("usb-b".to_owned(), [2, 2, 2])],
        "the pad after the one that went is still written"
    );
    gone.borrow_mut().clear();
    worker.apply(Command::Output(PAD, light([3, 3, 3])));
    worker.flush();
    worker.release();
    assert!(take_calls(&calls).is_empty(), "a closed pad is not written again");
}

#[test]
fn release_turns_off_the_trigger_effects_that_were_set() {
    let backend = FakeBackend {
        interfaces: vec![gamepad("usb-a", Transport::Usb), gamepad("usb-b", Transport::Usb)],
        ..Default::default()
    };
    let calls = backend.calls.clone();
    let mut worker = Worker::new(backend, true);
    worker.apply(connect(PAD, PadFamily::DualSense));
    worker.apply(connect(OTHER, PadFamily::DualSense));
    let pushing = InputTriggerEffect::Resistance {
        start: 0.0,
        strength: 1.0,
    };
    worker.apply(Command::Output(
        PAD,
        PadOutput {
            triggers: Some([pushing; 2]),
            light_bar: Some([7, 7, 7]),
        },
    ));
    worker.apply(Command::Output(OTHER, light([8, 8, 8])));
    worker.flush();
    take_calls(&calls);

    worker.release();
    let [HidCall::Write(path, report)] = &take_calls(&calls)[..] else {
        panic!("only the pad with trigger effects is written");
    };
    assert_eq!(path, "usb-a");
    assert_eq!((report[11], report[22]), (0x05, 0x05));
    assert_eq!(report[45..48], [7, 7, 7], "the light bar stays");
}

#[test]
fn run_writes_the_newest_outputs_of_a_burst_and_releases_at_the_end() {
    let backend = FakeBackend {
        interfaces: vec![gamepad("usb-a", Transport::Usb)],
        ..Default::default()
    };
    let calls = backend.calls.clone();
    let (commands, received) = channel();
    let weapon = InputTriggerEffect::Weapon {
        start: 0.25,
        end: 0.75,
        strength: 1.0,
    };
    commands.send(connect(PAD, PadFamily::DualSense)).unwrap();
    commands.send(Command::Output(PAD, light([1, 1, 1]))).unwrap();
    commands
        .send(Command::Output(
            PAD,
            PadOutput {
                triggers: Some([weapon, InputTriggerEffect::Off]),
                light_bar: Some([2, 2, 2]),
            },
        ))
        .unwrap();
    drop(commands);

    run(Worker::new(backend, true), &received);
    let calls = take_calls(&calls);
    assert_eq!(calls[..2], [HidCall::List(SONY, DUALSENSE), open("usb-a")]);
    let [HidCall::Write(_, burst), HidCall::Write(_, released)] = &calls[2..] else {
        panic!("one write for the burst and one for the release, got {calls:?}");
    };
    assert_eq!((burst[22], burst[11]), (0x25, 0x05));
    assert_eq!(burst[45..48], [2, 2, 2]);
    assert_eq!((released[22], released[11]), (0x05, 0x05));
}

/// A backend whose one pad forwards the light bar colour of each report.
struct Forward(Sender<[u8; 3]>);

impl HidBackend for Forward {
    type Handle = Forward;

    fn interfaces(&mut self, _: u16, _: u16) -> Vec<HidInterface> {
        vec![gamepad("usb-a", Transport::Usb)]
    }

    fn open(&mut self, _: &HidInterface) -> Option<Forward> {
        Some(Forward(self.0.clone()))
    }
}

impl HidHandle for Forward {
    fn write(&mut self, report: &[u8]) -> bool {
        self.0.send([report[45], report[46], report[47]]).is_ok()
    }
}

#[test]
fn run_writes_each_burst_as_it_comes() {
    let (commands, received) = channel();
    let (written, seen) = channel();
    let thread = std::thread::spawn(move || run(Worker::new(Forward(written), true), &received));
    let wait = std::time::Duration::from_secs(30);

    commands.send(connect(PAD, PadFamily::DualSense)).unwrap();
    commands.send(Command::Output(PAD, light([1, 1, 1]))).unwrap();
    assert_eq!(seen.recv_timeout(wait), Ok([1, 1, 1]));
    commands.send(Command::Output(PAD, light([2, 2, 2]))).unwrap();
    assert_eq!(
        seen.recv_timeout(wait),
        Ok([2, 2, 2]),
        "a later burst is written without waiting for the end"
    );
    drop(commands);
    thread.join().unwrap();
}
