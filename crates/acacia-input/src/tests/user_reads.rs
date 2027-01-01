use super::*;
use crate::engine::InputState;

fn gameplay() -> (Input, crate::ActionId) {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
"#,
    )
    .unwrap();
    let state = crate::tests::resource_from_asset(&config).unwrap();
    let jump = state.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    (state.into_input(), jump)
}

const GAMEPLAY: InputActionMap = InputActionMap::from_generated(1, "Gameplay");

#[test]
fn a_pushed_context_is_active_until_popped() {
    let (mut input, _) = gameplay();
    let user = input.primary_user();
    let context = input.push_context(user, GAMEPLAY, 3, InputBlocking::All).unwrap();
    assert_eq!(context.descriptor.map, "Gameplay");
    assert_eq!(context.descriptor.priority, 3);
    assert_eq!(context.descriptor.blocking, InputBlocking::All);
    assert_eq!(context.session, Some(RUST_SCRIPT_SESSION));
    assert!(input.context_is_active(user, &context));
    assert!(input.pop_context(user, &context));
    assert!(!input.context_is_active(user, &context));
    assert!(!input.pop_context(user, &context));
    let missing = InputUser::from_index(7).unwrap();
    assert!(matches!(
        input.push_context(missing, GAMEPLAY, 0, InputBlocking::None),
        Err(InputContextError::UnknownUser)
    ));
    assert!(!input.context_is_active(missing, &context));
    assert!(!input.pop_context(missing, &context));
}

#[test]
fn a_user_without_devices_has_no_account_scheme_or_devices() {
    let (input, _) = gameplay();
    let user = input.primary_user();
    assert_eq!(input.user_platform_user(user), None);
    assert!(input.paired_devices(user).is_empty());
    assert!(input.scheme(user).is_none());
    assert!(input.paired_devices(InputUser::from_index(7).unwrap()).is_empty());
}

#[test]
fn the_trace_copies_the_users_intents_after_a_sequence() {
    let (mut input, jump) = gameplay();
    let user = input.primary_user();
    input.push_context(user, GAMEPLAY, 0, InputBlocking::None).unwrap();
    let mut state = InputState::from_input(input);
    state.drive_keyboard_held(&["Space"]);
    state.resolve_current_raw_state(0.125);
    let input = state.into_input();
    let user = input.primary_user();
    let mut trace = vec![InputIntent::default(); 8];
    let count = input.read_trace(user, 0, &mut trace);
    assert!(count > 0);
    assert!(trace[..count].iter().all(|intent| intent.action_id == jump));
    assert_eq!(input.read_trace(user, 0, &mut []), count);
    let last = trace[count - 1].sequence;
    assert_eq!(input.read_trace(user, last, &mut trace), 0);
    assert_eq!(input.read_trace(InputUser::from_index(7).unwrap(), 0, &mut trace), 0);
}

#[test]
fn a_binding_shows_its_control_name_without_a_device() {
    let (input, jump) = gameplay();
    let user = input.primary_user();
    let slot = input
        .binding_slot(user, jump, "", 0, crate::InputCompositePart::None)
        .unwrap();
    assert_eq!(input.binding_display_name(&slot).unwrap(), "Space");
    assert_eq!(input.binding_glyph(&slot), None);
}
