
use super::*;

#[test]
fn translate_floating_point_matches_same_scale_behavior() {
    // At equal DPI the ratio is 1.0, so this must reduce to plain origin-diff
    // plus the raw point -- the pre-fix arithmetic for the common case.
    let floating_pos = PhysicalPosition::new(300, 150);
    let main_pos = PhysicalPosition::new(100, 50);

    let (mx, my) = translate_floating_point(floating_pos, main_pos, 1.0, 1.0, 20.0, 10.0);

    assert_eq!((mx, my), (220.0, 110.0));
}

#[test]
fn translate_floating_point_rescales_the_point_at_mismatched_dpi() {
    // Floating window lives on a 2x-scaled monitor, main on a 1x monitor.
    // The origins still convert with MAIN's scale (ms = 1.0): (400-100)/1 =
    // 300, (200-50)/1 = 150. The incoming point converts with fs/ms = 2.0:
    // 20*2 = 40, 10*2 = 20.
    let floating_pos = PhysicalPosition::new(400, 200);
    let main_pos = PhysicalPosition::new(100, 50);

    let (mx, my) = translate_floating_point(floating_pos, main_pos, 2.0, 1.0, 20.0, 10.0);

    assert_eq!((mx, my), (340.0, 170.0));
}
