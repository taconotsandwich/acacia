use super::*;

#[test]
fn shift_swaps_the_wheel_axes_everywhere_but_macos() {
    let shift = UiActionModifiers::SHIFT;
    assert_eq!(wheel_axes([1.0, -2.0], shift, false), [-2.0, 1.0]);
    assert_eq!(wheel_axes([1.0, -2.0], shift, true), [1.0, -2.0]);
    assert_eq!(
        wheel_axes([1.0, -2.0], UiActionModifiers::EMPTY, false),
        [1.0, -2.0]
    );
}
