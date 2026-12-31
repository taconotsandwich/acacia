use super::super::tests::{OutputCall, RecordingOutputs, take};
use super::*;

const PAD: InputDeviceId = InputDeviceId(100);
const OTHER: InputDeviceId = InputDeviceId(101);

fn effect() -> InputTriggerEffect {
    InputTriggerEffect::Resistance {
        start: 0.25,
        strength: 1.0,
    }
}

fn red() -> Color {
    Color::new(1.0, 0.0, 0.0, 1.0)
}

fn bit(kind: PadOutputKind) -> u8 {
    1 << kind as u8
}

#[test]
fn without_a_backend_every_output_is_reported_unsupported_once_per_pad() {
    let mut outputs = PadOutputs::new(None);
    outputs.pad_changed(PadChange::Connected {
        device: PAD,
        ids: Some((0x054C, 0x0CE6)),
    });
    assert!(outputs.reported.is_empty());

    outputs.set_trigger_effect(PAD, GamepadTrigger::Left, effect());
    assert_eq!(outputs.reported[&PAD], bit(PadOutputKind::TriggerEffects));
    outputs.set_light_bar_color(PAD, red());
    assert_eq!(
        outputs.reported[&PAD],
        bit(PadOutputKind::TriggerEffects) | bit(PadOutputKind::LightBar)
    );
    outputs.set_trigger_haptics(PAD);
    assert_eq!(outputs.reported[&PAD], 0b111);
    outputs.stop(PAD);
    assert_eq!(outputs.reported[&PAD], 0b111, "a stop asks for no output");

    for kind in [
        PadOutputKind::TriggerMotors,
        PadOutputKind::TriggerEffects,
        PadOutputKind::LightBar,
    ] {
        assert!(!outputs.report_unsupported(PAD, kind), "{kind:?} was reported before");
        assert!(
            outputs.report_unsupported(OTHER, kind),
            "{kind:?} is new for another pad"
        );
        assert!(!outputs.report_unsupported(OTHER, kind));
    }

    outputs.pad_changed(PadChange::Disconnected(PAD));
    assert!(!outputs.reported.contains_key(&PAD));
    assert!(outputs.reported.contains_key(&OTHER));
    assert!(
        outputs.report_unsupported(PAD, PadOutputKind::LightBar),
        "a pad that comes back is told again"
    );
}

#[test]
fn each_output_kind_has_its_own_name_and_bit() {
    let kinds = [
        PadOutputKind::TriggerMotors,
        PadOutputKind::TriggerEffects,
        PadOutputKind::LightBar,
    ];
    assert_eq!(kinds.map(bit), [1, 2, 4]);
    assert_eq!(
        kinds.map(PadOutputKind::name),
        ["trigger motors", "adaptive trigger effects", "a light bar"]
    );
}

#[test]
fn a_backend_gets_every_request_and_what_it_lacks_is_reported() {
    let backend = RecordingOutputs {
        calls: Default::default(),
        has_outputs: true,
    };
    let calls = backend.calls.clone();
    let mut outputs = PadOutputs::new(Some(Box::new(backend)));

    outputs.pad_changed(PadChange::Connected {
        device: PAD,
        ids: Some((0x054C, 0x0CE6)),
    });
    outputs.pad_changed(PadChange::Connected {
        device: OTHER,
        ids: None,
    });
    outputs.set_trigger_effect(PAD, GamepadTrigger::Right, effect());
    outputs.set_light_bar_color(PAD, red());
    outputs.stop(PAD);
    outputs.pad_changed(PadChange::Disconnected(PAD));
    assert_eq!(
        take(&calls),
        [
            OutputCall::Connect(PAD, 0x054C, 0x0CE6),
            OutputCall::TriggerEffect(PAD, GamepadTrigger::Right, effect()),
            OutputCall::LightBar(PAD, red()),
            OutputCall::Stop(PAD),
            OutputCall::Disconnect(PAD),
        ]
    );
    assert!(outputs.reported.is_empty(), "an output the pad has is not reported");

    outputs.set_trigger_haptics(PAD);
    assert!(take(&calls).is_empty(), "no backend drives trigger motors");
    assert_eq!(outputs.reported[&PAD], bit(PadOutputKind::TriggerMotors));

    let backend = RecordingOutputs {
        calls: Default::default(),
        has_outputs: false,
    };
    let mut outputs = PadOutputs::new(Some(Box::new(backend)));
    outputs.set_trigger_effect(PAD, GamepadTrigger::Left, effect());
    assert_eq!(outputs.reported[&PAD], bit(PadOutputKind::TriggerEffects));
    outputs.set_light_bar_color(OTHER, red());
    assert_eq!(outputs.reported[&OTHER], bit(PadOutputKind::LightBar));
}
