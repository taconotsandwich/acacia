use super::*;

fn descriptor(name: &str, priority: i32, maps: &[&str], modal: bool) -> InputContextDescriptor {
    InputContextDescriptor {
        name: name.to_string(),
        priority,
        maps: maps.iter().map(|s| s.to_string()).collect(),
        consume_all: false,
        modal,
    }
}

#[test]
fn push_single_context_is_returned() {
    let mut stack = ContextStack::new();
    let ctx = stack.push(descriptor("gameplay", 0, &["gameplay"], false));
    assert_eq!(ctx.id, 0);
    assert_eq!(ctx.descriptor.name, "gameplay");
    assert_eq!(stack.len(), 1);
}

#[test]
fn push_multiple_sorted_by_priority_desc() {
    let mut stack = ContextStack::new();
    let low = stack.push(descriptor("low", 0, &["low"], false));
    let high = stack.push(descriptor("high", 10, &["high"], false));
    let mid = stack.push(descriptor("mid", 5, &["mid"], false));

    let ids: Vec<u32> = stack.iter().map(|c| c.id).collect();
    assert_eq!(ids[0], high.id);
    assert_eq!(ids[1], mid.id);
    assert_eq!(ids[2], low.id);
}

#[test]
fn push_same_priority_sorted_by_id_desc() {
    let mut stack = ContextStack::new();
    let first = stack.push(descriptor("first", 5, &[], false));
    let second = stack.push(descriptor("second", 5, &[], false));

    let ids: Vec<u32> = stack.iter().map(|c| c.id).collect();
    assert_eq!(ids[0], second.id);
    assert_eq!(ids[1], first.id);
}

#[test]
fn pop_removes_context_and_recycles_bit() {
    let mut stack = ContextStack::new();
    let ctx = stack.push(descriptor("a", 0, &[], false));
    let bit = ctx.consumer_bit;
    let removed = stack.pop(ctx.id).expect("should remove");
    assert_eq!(removed.id, ctx.id);
    assert_eq!(stack.len(), 0);
    assert!(stack.free_bits.contains(&bit));
}

#[test]
fn pop_returns_none_for_unknown_id() {
    let mut stack = ContextStack::new();
    assert!(stack.pop(99).is_none());
}

#[test]
fn is_blocked_modal_context_blocks_lower_priority() {
    let mut stack = ContextStack::new();
    let low = stack.push(descriptor("low", 0, &[], false));
    stack.push(descriptor("modal", 10, &[], true));

    assert!(stack.is_blocked(low.id));
}

#[test]
fn is_blocked_non_modal_does_not_block() {
    let mut stack = ContextStack::new();
    let low = stack.push(descriptor("low", 0, &[], false));
    stack.push(descriptor("high", 10, &[], false));

    assert!(!stack.is_blocked(low.id));
}

#[test]
fn is_blocked_modal_does_not_block_same_or_higher_priority() {
    let mut stack = ContextStack::new();
    let high = stack.push(descriptor("high", 10, &[], false));
    stack.push(descriptor("modal", 5, &[], true));

    assert!(!stack.is_blocked(high.id));
}

#[test]
fn active_maps_collects_from_non_blocked_contexts() {
    let mut stack = ContextStack::new();
    let _low = stack.push(descriptor("low", 0, &["low_map"], false));
    stack.push(descriptor("modal", 10, &["modal_map"], true));

    let maps = stack.active_maps();
    assert!(maps.contains(&"modal_map"));
    assert!(!maps.contains(&"low_map"));
}

#[test]
fn active_maps_all_when_no_modal() {
    let mut stack = ContextStack::new();
    stack.push(descriptor("a", 0, &["map_a"], false));
    stack.push(descriptor("b", 5, &["map_b"], false));

    let maps = stack.active_maps();
    assert!(maps.contains(&"map_a"));
    assert!(maps.contains(&"map_b"));
}

#[test]
fn active_maps_into_reuses_storage_and_matches_active_maps() {
    let mut stack = ContextStack::new();
    stack.push(descriptor("a", 0, &["map_a"], false));
    stack.push(descriptor("b", 5, &["map_b"], false));

    let expected = stack.active_maps();
    let mut maps = Vec::with_capacity(4);
    let capacity = maps.capacity();
    stack.active_maps_into(&mut maps);

    assert_eq!(maps.capacity(), capacity);
    assert_eq!(maps.len(), expected.len());
    for expected_map in expected {
        assert!(maps.iter().any(|map| map == expected_map));
    }
}

#[test]
fn consumer_bit_for_returns_correct_bit() {
    let mut stack = ContextStack::new();
    let ctx = stack.push(descriptor("x", 0, &[], false));
    assert_eq!(stack.consumer_bit_for(ctx.id), Some(ctx.consumer_bit));
    assert_eq!(stack.consumer_bit_for(999), None);
}

#[test]
fn bit_recycling_reuses_freed_bit() {
    let mut stack = ContextStack::new();
    let first = stack.push(descriptor("first", 0, &[], false));
    let first_bit = first.consumer_bit;
    stack.pop(first.id);

    let second = stack.push(descriptor("second", 0, &[], false));
    assert_eq!(second.consumer_bit, first_bit);
}

#[test]
fn pop_session_removes_only_that_sessions_contexts() {
    let mut stack = ContextStack::new();
    let native = stack.push(descriptor("native", 0, &["native"], false));
    let first = stack.push_for_session(descriptor("first", 5, &["first"], false), 1);
    let second = stack.push_for_session(descriptor("second", 0, &["second"], false), 1);
    let next = stack.push_for_session(descriptor("next", 0, &["next"], false), 2);

    assert_eq!(stack.pop_session(1), 2);

    let ids: Vec<u32> = stack.iter().map(|c| c.id).collect();
    assert_eq!(ids, vec![next.id, native.id]);
    let recycled = stack.push_for_session(descriptor("recycled", 0, &[], false), 2);
    assert!([first.consumer_bit, second.consumer_bit].contains(&recycled.consumer_bit));
    assert_eq!(stack.pop_session(1), 0);
}
