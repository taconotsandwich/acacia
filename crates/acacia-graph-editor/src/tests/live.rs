use super::*;

#[test]
fn choose_debug_target_prefers_pin_then_hierarchy_then_first() {
    let a = Uuid::from_u128(1);
    let b = Uuid::from_u128(2);
    let c = Uuid::from_u128(3);
    let other = Uuid::from_u128(99);
    let targets = [a, b, c];

    assert_eq!(choose_debug_target(&targets, Some(c), &[b]), Some(c));
    assert_eq!(choose_debug_target(&targets, Some(other), &[b]), Some(b));
    assert_eq!(choose_debug_target(&targets, None, &[other, b, a]), Some(b));
    assert_eq!(choose_debug_target(&targets, None, &[other]), Some(a));
    assert_eq!(choose_debug_target(&[], Some(a), &[a]), None);
}

#[test]
fn status_names_match_wire_spelling() {
    assert_eq!(GraphLiveStatus::Inactive.as_str(), "inactive");
    assert_eq!(GraphLiveStatus::Active.as_str(), "active");
    assert_eq!(GraphLiveStatus::Succeeded.as_str(), "succeeded");
    assert_eq!(GraphLiveStatus::Failed.as_str(), "failed");
}
