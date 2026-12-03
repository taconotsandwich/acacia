//! Motion values carried across the motion port.

use crate::motion::UiIterationCount;

#[test]
fn an_iteration_count_is_its_number_or_infinity() {
    assert_eq!(UiIterationCount::Finite(2.5).count(), 2.5);
    assert_eq!(UiIterationCount::Finite(0.0).count(), 0.0);
    assert_eq!(UiIterationCount::Infinite.count(), f32::INFINITY);
}
