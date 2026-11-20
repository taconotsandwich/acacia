use super::priority_score;

#[test]
fn priority_and_audibility_order_physical_candidates() {
    assert!(priority_score(128, 1.0) > priority_score(128, 0.1));
    assert!(priority_score(255, 0.0) > priority_score(0, 1.0));
    assert_eq!(priority_score(128, f32::NAN), f32::NEG_INFINITY);
}
