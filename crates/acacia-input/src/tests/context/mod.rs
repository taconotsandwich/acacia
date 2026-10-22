use super::*;

fn descriptor(
    name: &str,
    priority: i32,
    map: &str,
    blocking: InputBlocking,
) -> InputContextDescriptor {
    InputContextDescriptor {
        name: name.into(),
        priority,
        map: map.into(),
        blocking,
    }
}

#[test]
fn push_single_context_is_returned() {
    let mut stack = ContextStack::new();
    let context = stack
        .push(descriptor("gameplay", 0, "Gameplay", InputBlocking::None))
        .unwrap();
    assert_eq!(context.id, 0);
    assert_eq!(context.descriptor.name, "gameplay");
    assert_eq!(stack.len(), 1);
}

#[test]
fn contexts_resolve_by_descending_priority_then_newest_first() {
    let mut stack = ContextStack::new();
    let low = stack
        .push(descriptor("low", 0, "Low", InputBlocking::None))
        .unwrap();
    let first = stack
        .push(descriptor("first", 10, "First", InputBlocking::None))
        .unwrap();
    let mid = stack
        .push(descriptor("mid", 5, "Mid", InputBlocking::None))
        .unwrap();
    let second = stack
        .push(descriptor("second", 10, "Second", InputBlocking::None))
        .unwrap();
    assert_eq!(
        stack.iter().map(|context| context.id).collect::<Vec<_>>(),
        vec![second.id, first.id, mid.id, low.id]
    );
}

#[test]
fn pop_removes_only_the_requested_context() {
    let mut stack = ContextStack::new();
    let first = stack
        .push(descriptor("first", 0, "First", InputBlocking::None))
        .unwrap();
    let second = stack
        .push(descriptor("second", 0, "Second", InputBlocking::None))
        .unwrap();
    assert_eq!(stack.pop(first.id).unwrap().id, first.id);
    assert_eq!(stack.len(), 1);
    assert_eq!(stack.iter().next().unwrap().id, second.id);
    assert!(stack.pop(first.id).is_none());
    assert!(stack.pop(999).is_none());
}

#[test]
fn all_blocks_lower_and_older_equal_priority_contexts() {
    let mut stack = ContextStack::new();
    let low = stack
        .push(descriptor("low", 0, "Low", InputBlocking::None))
        .unwrap();
    let older = stack
        .push(descriptor("older", 10, "Older", InputBlocking::None))
        .unwrap();
    let blocker = stack
        .push(descriptor("blocker", 10, "Menu", InputBlocking::All))
        .unwrap();
    let higher = stack
        .push(descriptor("higher", 11, "Debug", InputBlocking::None))
        .unwrap();
    assert!(stack.is_blocked(low.id));
    assert!(stack.is_blocked(older.id));
    assert!(!stack.is_blocked(blocker.id));
    assert!(!stack.is_blocked(higher.id));
    assert!(!stack.is_blocked(999));
    assert_eq!(stack.active_maps(), vec!["Debug", "Menu"]);
}

#[test]
fn bound_controls_keeps_lower_maps_available_for_control_masking() {
    let mut stack = ContextStack::new();
    let low = stack
        .push(descriptor("gameplay", 0, "Gameplay", InputBlocking::None))
        .unwrap();
    stack
        .push(descriptor("menu", 10, "Menu", InputBlocking::BoundControls))
        .unwrap();
    assert!(!stack.is_blocked(low.id));
    assert_eq!(stack.active_maps(), vec!["Menu", "Gameplay"]);
}

#[test]
fn duplicate_maps_are_selected_once_at_the_highest_context() {
    let mut stack = ContextStack::new();
    stack
        .push(descriptor("first", 0, "Gameplay", InputBlocking::None))
        .unwrap();
    stack
        .push(descriptor("menu", 5, "Menu", InputBlocking::None))
        .unwrap();
    stack
        .push(descriptor("second", 10, "Gameplay", InputBlocking::None))
        .unwrap();
    assert_eq!(stack.active_maps(), vec!["Gameplay", "Menu"]);
}

#[test]
fn failed_push_keeps_existing_contexts_and_allows_a_later_push_after_pop() {
    let mut stack = ContextStack::new();
    let first = stack
        .push(descriptor("first", 0, "Gameplay", InputBlocking::None))
        .unwrap();
    for _ in 1..64 {
        stack
            .push(descriptor("next", 0, "Gameplay", InputBlocking::None))
            .unwrap();
    }
    assert_eq!(
        stack
            .push(descriptor("full", 0, "Gameplay", InputBlocking::None))
            .unwrap_err(),
        InputContextError::Capacity
    );
    assert_eq!(stack.len(), 64);
    stack.pop(first.id).unwrap();
    let next = stack
        .push(descriptor("next", 0, "Gameplay", InputBlocking::None))
        .unwrap();
    assert_eq!(next.id, 64);
}

#[test]
fn an_empty_map_is_a_recoverable_error() {
    let mut stack = ContextStack::new();
    assert_eq!(
        stack
            .push(descriptor("empty", 0, "", InputBlocking::None))
            .unwrap_err(),
        InputContextError::InvalidMap
    );
    assert!(stack.is_empty());
}

#[test]
fn pop_session_removes_only_that_sessions_contexts() {
    let mut stack = ContextStack::new();
    let native = stack
        .push(descriptor("native", 0, "Native", InputBlocking::None))
        .unwrap();
    stack
        .push_for_session(descriptor("first", 5, "First", InputBlocking::None), 1)
        .unwrap();
    stack
        .push_for_session(descriptor("second", 0, "Second", InputBlocking::None), 1)
        .unwrap();
    let next = stack
        .push_for_session(descriptor("next", 0, "Next", InputBlocking::None), 2)
        .unwrap();

    assert_eq!(stack.pop_session(1), 2);

    let ids: Vec<u32> = stack.iter().map(|c| c.id).collect();
    assert_eq!(ids, vec![next.id, native.id]);
    assert_eq!(stack.pop_session(1), 0);
}

#[test]
fn pop_session_frees_the_capacity_its_contexts_held() {
    let mut stack = ContextStack::new();
    for _ in 0..64 {
        stack
            .push_for_session(descriptor("leaked", 0, "Gameplay", InputBlocking::None), 1)
            .unwrap();
    }
    assert_eq!(
        stack
            .push_for_session(descriptor("full", 0, "Gameplay", InputBlocking::None), 2)
            .unwrap_err(),
        InputContextError::Capacity
    );

    assert_eq!(stack.pop_session(1), 64);

    stack
        .push_for_session(descriptor("next", 0, "Gameplay", InputBlocking::None), 2)
        .unwrap();
    assert_eq!(stack.len(), 1);
}
