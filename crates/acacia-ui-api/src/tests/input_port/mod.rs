//! What the input port carries between `acacia-input` and the UI.

use crate::abi::UIUnitScalar;
use crate::ids::UIPointerId;
use crate::input::{UIPointerButton, UIPointerButtons, UIPointerType};
use crate::input_port::{
    UIInputDeviceKind, UIInputPointerFrame, UIInputPointerStep, UIInputPort, UIInputPromptInfo, UIInputTextEditKeys,
};

fn pressed_touch() -> UIInputPointerFrame {
    UIInputPointerFrame {
        pointer: UIPointerId::new(4),
        pointer_type: UIPointerType::Touch,
        pressure: UIUnitScalar::ONE,
        position: [30.0, 40.0],
        delta: [2.0, -1.0],
        ray: None,
        any_held: true,
        down: Some(UIPointerButton::Primary),
        up: Some(UIPointerButton::Primary),
        cancel: None,
        buttons: UIPointerButtons::PRIMARY,
        click_count: 2,
        away: false,
    }
}

#[test]
fn a_step_at_rest_keeps_where_each_pointer_is_but_not_what_it_did() {
    let step = UIInputPointerStep::new(vec![pressed_touch()]);
    let rest = step.at_rest();
    assert_eq!(rest.primary, step.primary);
    assert_eq!(
        rest.primary_frame(),
        UIInputPointerFrame {
            delta: [0.0, 0.0],
            down: None,
            up: None,
            ..pressed_touch()
        }
    );
}

#[test]
fn a_cancelled_contact_leads_the_step_and_rests_uncancelled() {
    let resting = UIInputPointerFrame {
        pointer: UIPointerId::new(2),
        delta: [0.0, 0.0],
        any_held: false,
        down: None,
        up: None,
        ..pressed_touch()
    };
    let cancelled = UIInputPointerFrame {
        pointer: UIPointerId::new(9),
        cancel: Some(UIPointerButton::Primary),
        ..resting
    };
    let step = UIInputPointerStep::new(vec![resting, cancelled]);
    assert_eq!(step.primary, 1, "the contact whose press ended is this step's pointer");
    assert_eq!(step.at_rest().primary_frame().cancel, None);
}

#[test]
fn every_editing_key_but_the_modifiers_counts_as_a_key() {
    let keys: [fn(&mut UIInputTextEditKeys) -> &mut bool; 8] = [
        |keys| &mut keys.backspace,
        |keys| &mut keys.delete,
        |keys| &mut keys.left,
        |keys| &mut keys.right,
        |keys| &mut keys.up,
        |keys| &mut keys.down,
        |keys| &mut keys.home,
        |keys| &mut keys.end,
    ];
    for (index, key) in keys.into_iter().enumerate() {
        let mut pressed = UIInputTextEditKeys::default();
        *key(&mut pressed) = true;
        assert!(pressed.any(), "key {index} alone is a key");
    }
    assert!(!UIInputTextEditKeys::default().any());
    let modifiers = UIInputTextEditKeys {
        extend: true,
        word: true,
        ..UIInputTextEditKeys::default()
    };
    assert!(!modifiers.any(), "extend and word only change another key");
}

fn prompt(action: &str, scheme: Option<&str>, display_name: &str) -> UIInputPromptInfo {
    UIInputPromptInfo {
        action: action.into(),
        scheme: scheme.map(Into::into),
        display_name: display_name.into(),
        ..UIInputPromptInfo::default()
    }
}

#[test]
fn a_prompt_resolves_for_its_scheme_or_falls_back_to_the_unscoped_one() {
    let mut port = UIInputPort::new();
    port.set_prompts(
        Some("Gamepad".into()),
        UIInputDeviceKind::Gamepad,
        vec![
            prompt("jump", Some("Gamepad"), "A"),
            prompt("jump", None, "Space"),
            prompt("fire", Some("Keyboard"), "F"),
        ],
    );
    let names: Vec<&str> = port.prompts().iter().map(|entry| entry.display_name.as_str()).collect();
    assert_eq!(names, ["A", "Space", "F"]);
    assert_eq!(port.active_scheme(), Some("Gamepad"));
    assert_eq!(port.active_device_kind(), UIInputDeviceKind::Gamepad);

    let shown = |action: &str, scheme: Option<&str>| {
        port.resolve_prompt(action, scheme)
            .map(|entry| entry.display_name.as_str())
    };
    assert_eq!(
        shown("jump", None),
        Some("Space"),
        "no scheme prefers the unscoped entry"
    );
    assert_eq!(shown("jump", Some("Gamepad")), Some("A"));
    assert_eq!(
        shown("jump", Some("gamepad")),
        Some("A"),
        "a scheme matches in any case"
    );
    assert_eq!(shown("jump", Some("  ")), Some("Space"), "a blank scheme names none");
    assert_eq!(shown("fire", None), Some("F"), "with no unscoped entry, any scheme's");
    assert_eq!(shown("fire", Some("Gamepad")), None);
    assert_eq!(shown("crouch", None), None);
}
