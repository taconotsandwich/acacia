use acacia_editor::presentation::game_view::{GameViewScale, GameViewTransform};
use acacia_editor::presentation::GameViewSize;

#[test]
fn fit_and_pixel_scale_map_through_centering_clipping_and_pan() {
    let fitted = GameViewTransform::new(
        [512.0, 512.0],
        (1024, 512),
        GameViewScale::Fit,
        [100.0, -80.0],
    );
    assert_eq!(fitted.size, [512.0, 256.0]);
    assert_eq!(fitted.offset, [0.0, 128.0]);
    assert_eq!(fitted.pan, [0.0, 0.0]);
    assert_eq!(fitted.point([256.0, 256.0]), [512.0, 256.0]);
    let scaled = GameViewTransform::new(
        [512.0, 512.0],
        (1024, 512),
        GameViewScale::Pixels(2.0),
        [100.0, -80.0],
    );
    assert_eq!(scaled.size, [2048.0, 1024.0]);
    assert_eq!(scaled.offset, [-668.0, -336.0]);
    assert_eq!(scaled.point([256.0, 256.0]), [462.0, 296.0]);
    let bounded = GameViewTransform::new(
        [512.0, 512.0],
        (1024, 512),
        GameViewScale::Pixels(2.0),
        [10000.0, -10000.0],
    );
    assert_eq!(bounded.pan, [768.0, -256.0]);
}

#[test]
fn one_x_is_one_physical_pixel_and_zoom_never_changes_the_render_target() {
    let target = GameViewSize::Fixed {
        width: 640,
        height: 360,
    };
    let render = target.resolve((800, 600), 2.0);
    assert_eq!(render, (640, 360));
    for scale in [
        GameViewScale::Fit,
        GameViewScale::Pixels(1.0),
        GameViewScale::Pixels(5.0),
    ] {
        let transform = GameViewTransform::new([800.0, 600.0], render, scale, [0.0; 2]);
        assert_eq!(target.resolve((800, 600), 2.0), render);
        assert_eq!(transform.point([400.0, 300.0]), [320.0, 180.0]);
    }
    let physical =
        GameViewTransform::new([800.0, 600.0], render, GameViewScale::Pixels(1.0), [0.0; 2]);
    assert_eq!(physical.size, [640.0, 360.0]);
    assert_eq!(physical.offset, [80.0, 120.0]);
    assert_eq!(physical.point([200.0 * 2.0, 150.0 * 2.0]), [320.0, 180.0]);
}

#[test]
fn scale_rejects_nonfinite_zero_negative_and_above_five() {
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.0, 5.01] {
        assert!(GameViewScale::Pixels(value).validate().is_err());
    }
    for scale in [
        GameViewScale::Fit,
        GameViewScale::Pixels(0.25),
        GameViewScale::Pixels(1.0),
        GameViewScale::Pixels(5.0),
    ] {
        assert!(scale.validate().is_ok());
    }
}
