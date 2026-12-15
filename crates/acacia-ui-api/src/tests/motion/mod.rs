//! Motion values carried across the motion port.

use crate::motion::UIIterationCount;

#[test]
fn an_iteration_count_is_its_number_or_infinity() {
    assert_eq!(UIIterationCount::Finite(2.5).count(), 2.5);
    assert_eq!(UIIterationCount::Finite(0.0).count(), 0.0);
    assert_eq!(UIIterationCount::Infinite.count(), f32::INFINITY);
}
