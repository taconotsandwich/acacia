use super::timeline_clip_blend_weight;

#[test]
fn clip_blend_weight_is_zero_before_and_after_the_clip() {
    assert_eq!(timeline_clip_blend_weight(1.0, 2.0, 0.0, 0.0, 0.5), 0.0);
    assert_eq!(timeline_clip_blend_weight(1.0, 2.0, 0.0, 0.0, 3.0), 0.0);
    assert_eq!(timeline_clip_blend_weight(1.0, 2.0, 0.0, 0.0, 2.0), 1.0);
}
