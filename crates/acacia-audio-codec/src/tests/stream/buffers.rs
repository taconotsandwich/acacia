use super::*;

#[test]
fn threshold_frames_round_a_percentage_of_the_ring_up() {
    assert_eq!(threshold_frames(1_000, 50), 500);
    assert_eq!(threshold_frames(1_001, 50), 501);
    assert_eq!(threshold_frames(99, 25), 25);
    assert_eq!(threshold_frames(4_800, 100), 4_800);
    assert_eq!(threshold_frames(4_800, 0), 0);
}
