use super::*;
use glam::Quat;

#[cfg(feature = "acacia-animation3d")]
#[test]
fn rotations_are_normalised_and_a_degenerate_one_is_an_error() {
    let rotation = quat_from_array([0.0, 0.0, 0.0, 2.0], "rotation").unwrap();
    assert_eq!(rotation, Quat::IDENTITY);

    // The second one has finite parts whose squared length overflows.
    for parts in [[0.0; 4], [1e30, 0.0, 0.0, 0.0]] {
        let message = quat_from_array(parts, "rotation")
            .expect_err("a degenerate rotation must be rejected")
            .to_string();
        assert!(
            message.contains("rotation: must be a non-zero quaternion with a finite length"),
            "{message}"
        );
    }
}
