use super::*;

#[test]
fn non_negative_takes_zero_and_refuses_what_is_below_or_not_finite() {
    assert_eq!(non_negative(0.0, NavAgentError::InvalidSpeed), Ok(0.0));
    assert_eq!(non_negative(2.5, NavAgentError::InvalidSpeed), Ok(2.5));
    assert_eq!(
        non_negative(-0.5, NavAgentError::InvalidSpeed),
        Err(NavAgentError::InvalidSpeed(-0.5))
    );
    for value in [f32::NAN, f32::INFINITY] {
        assert!(non_negative(value, NavAgentError::InvalidRadius).is_err());
    }
}

#[test]
fn avoidance_priority_ends_at_99() {
    assert_eq!(avoidance_priority(0), Ok(0));
    assert_eq!(avoidance_priority(99), Ok(99));
    assert_eq!(
        avoidance_priority(100),
        Err(NavAgentError::InvalidAvoidancePriority(100))
    );
}

#[test]
fn positive_shape_refuses_a_flat_dimension() {
    assert_eq!(positive_shape("radius", &[0.1]), Ok(()));
    for dimensions in [[1.0, 0.0], [-1.0, 1.0], [f32::NAN, 1.0], [1.0, f32::INFINITY]] {
        assert_eq!(
            positive_shape("half_extents", &dimensions),
            Err(NavObstacleError::InvalidShape("half_extents"))
        );
    }
}
