use super::*;
use crate::{Input, TextInputOptions};

#[test]
fn ending_the_rust_session_ends_its_text_sessions_and_keeps_the_others() {
    let mut input = Input::new();
    let rust = input.begin_text_input(TextInputOptions::default()).unwrap();
    let managed = InputState::of_mut(&mut input)
        .begin_text_session(1, TextInputOptions::default())
        .unwrap();

    InputState::of_mut(&mut input).end_script_session(RUST_SCRIPT_SESSION);
    assert!(!rust.is_active(&input));
    assert!(InputState::of(&input).text_session_is_open(managed));
    assert!(InputState::of(&input).text_input_claimed());

    InputState::of_mut(&mut input).end_script_session(1);
    assert!(!InputState::of(&input).text_session_is_open(managed));
    assert!(!InputState::of(&input).text_input_claimed());
}

#[cfg(feature = "action-maps")]
#[test]
fn ending_a_session_pops_its_contexts_for_every_user_and_keeps_the_others() {
    use crate::{InputActionMap, InputBlocking, InputContextDescriptor};

    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&config).unwrap().into_input();
    let gameplay = InputActionMap::from_generated(1, "Gameplay");
    let primary = input.primary_user();
    let second = input.add_user().unwrap();
    let rust = [primary, second].map(|user| {
        let context = input.push_context(user, gameplay, 0, InputBlocking::None).unwrap();
        (user, context)
    });
    let managed = InputState::of_mut(&mut input)
        .user_mut(second)
        .unwrap()
        .context_stack
        .push_for_session(
            InputContextDescriptor {
                name: "Gameplay".into(),
                priority: 0,
                map: "Gameplay".into(),
                blocking: InputBlocking::None,
            },
            1,
        )
        .unwrap();

    InputState::of_mut(&mut input).end_script_session(RUST_SCRIPT_SESSION);
    for (user, context) in &rust {
        assert!(!input.context_is_active(*user, context));
    }
    assert!(input.context_is_active(second, &managed));

    InputState::of_mut(&mut input).end_script_session(1);
    assert!(!input.context_is_active(second, &managed));
}
