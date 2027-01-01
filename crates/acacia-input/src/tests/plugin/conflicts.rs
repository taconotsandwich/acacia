fn u6_swap(input: &mut InputState, slot: &crate::InputBindingSlot, path: &str) {
    let swapped = input
        .apply_rebind_candidate(slot, path, crate::InputConflictPolicy::Swap)
        .unwrap();
    assert!(swapped.is_some());
}
#[test]
fn swap_policy_moves_the_old_control_to_the_conflicting_slot() {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Jump]
type="Button"
[[maps.Gameplay.actions.Jump.bindings]]
path="Keyboard/Space"
[maps.Gameplay.actions.Move]
type="Vector2"
[[maps.Gameplay.actions.Move.bindings]]
composite="Directions"
parts={up="Keyboard/KeyW", down="Keyboard/KeyS", left="Keyboard/KeyA", right="Keyboard/KeyD"}
"#,
    );
    let user = input.primary_user();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let movement = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    let jump_slot = input
        .binding_slot(user, jump, "", 0, crate::InputCompositePart::None)
        .unwrap();
    let up = input
        .binding_slot(user, movement, "", 0, crate::InputCompositePart::Up)
        .unwrap();
    u6_swap(&mut input, &jump_slot, "Keyboard/KeyW");
    assert_eq!(input.binding_path(&jump_slot).unwrap(), "Keyboard/KeyW");
    assert_eq!(input.binding_path(&up).unwrap(), "Keyboard/Space");
    let down = input
        .binding_slot(user, movement, "", 0, crate::InputCompositePart::Down)
        .unwrap();
    assert_eq!(input.binding_path(&down).unwrap(), "Keyboard/KeyS");
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", InputValue::Button(true))],
    );
    assert_eq!(
        input.primary().intent_log.current_value(movement),
        InputValue::Vector2(Vector2::new(0.0, 1.0))
    );
    assert!(!input.primary().intent_log.is_pressed(jump));
}

#[test]
fn reject_is_atomic_allow_keeps_conflicts_and_lookups_are_user_local() {
    let mut input = u5_resource();
    let user = input.primary_user();
    let other_user = input.add_user().unwrap();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let other = input.action_maps.maps["Gameplay"].actions["Other"].action_id;
    let slot = input
        .binding_slot(user, jump, "", 0, crate::InputCompositePart::None)
        .unwrap();
    let conflict = input
        .binding_slot(user, other, "", 0, crate::InputCompositePart::None)
        .unwrap();
    assert_eq!(
        input
            .try_find_binding_conflict(&slot, "Keyboard/Enter")
            .unwrap(),
        Some(conflict.clone())
    );
    assert_eq!(
        input.apply_rebind_candidate(&slot, "Keyboard/Enter", crate::InputConflictPolicy::Reject),
        Err(crate::BindingError::Conflict)
    );
    assert_eq!(input.binding_path(&slot).unwrap(), "Keyboard/Space");
    assert_eq!(input.binding_path(&conflict).unwrap(), "Keyboard/Enter");
    input
        .apply_rebind_candidate(&slot, "Keyboard/Enter", crate::InputConflictPolicy::Allow)
        .unwrap();
    let second_slot = input
        .binding_slot(other_user, jump, "", 0, crate::InputCompositePart::None)
        .unwrap();
    assert_eq!(input.binding_path(&second_slot).unwrap(), "Keyboard/Space");
    input.reset_all_bindings(user).unwrap();
    assert_eq!(input.binding_path(&slot).unwrap(), "Keyboard/Space");
}

#[test]
fn rejected_rebind_finishes_once_and_consumes_its_candidate() {
    let mut input = u5_resource();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let slot = input
        .binding_slot(
            input.primary_user(),
            jump,
            "",
            0,
            crate::InputCompositePart::None,
        )
        .unwrap();
    let handle = input
        .start_rebind(&slot, crate::InputRebindOptions::default())
        .unwrap();
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Enter", InputValue::Button(true))],
    );
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Rejected {
            path: "Keyboard/Enter".into()
        })
    );
    assert_eq!(input.rebind_candidate(handle), Some("Keyboard/Enter"));
    assert_eq!(input.binding_path(&slot).unwrap(), "Keyboard/Space");
    assert!(input.primary().pending_action_events.is_empty());
    assert_eq!(input.primary().rebind_operations.finished.len(), 1);
    input.poll_tick(0.125).unwrap();
    assert_eq!(input.primary().rebind_operations.finished.len(), 1);
}
