use super::*;
use crate::WindowState;

const EVERY_ORIENTATION: [ScreenOrientation; 4] = [
    ScreenOrientation::Portrait,
    ScreenOrientation::PortraitUpsideDown,
    ScreenOrientation::LandscapeLeft,
    ScreenOrientation::LandscapeRight,
];

#[test]
fn each_orientation_has_its_own_bit_and_all_holds_the_four() {
    let bits = EVERY_ORIENTATION.map(|orientation| orientations_of(orientation).bits());
    assert_eq!(bits, [1, 2, 4, 8]);
    assert_eq!(ScreenOrientations::NONE.bits(), 0);
    assert_eq!(ScreenOrientations::ALL.bits(), 15);
    assert_eq!(ScreenOrientations::default(), ScreenOrientations::NONE);
    assert_eq!(
        ScreenOrientations::PORTRAIT
            | ScreenOrientations::PORTRAIT_UPSIDE_DOWN
            | ScreenOrientations::LANDSCAPE_LEFT
            | ScreenOrientations::LANDSCAPE_RIGHT,
        ScreenOrientations::ALL
    );
}

#[test]
fn from_bits_takes_every_set_and_refuses_a_bit_that_names_no_orientation() {
    for bits in 0..=15 {
        assert_eq!(
            ScreenOrientations::from_bits(bits).map(ScreenOrientations::bits),
            Some(bits)
        );
    }
    assert_eq!(ScreenOrientations::from_bits(16), None);
    assert_eq!(ScreenOrientations::from_bits(17), None);
    assert_eq!(ScreenOrientations::from_bits(u8::MAX), None);
}

#[test]
fn contains_asks_for_every_orientation_of_the_argument() {
    let landscape = ScreenOrientations::LANDSCAPE_LEFT | ScreenOrientations::LANDSCAPE_RIGHT;
    assert!(landscape.contains(ScreenOrientations::LANDSCAPE_LEFT));
    assert!(landscape.contains(landscape));
    assert!(landscape.contains(ScreenOrientations::NONE));
    assert!(!landscape.contains(ScreenOrientations::PORTRAIT));
    assert!(!landscape.contains(ScreenOrientations::LANDSCAPE_LEFT | ScreenOrientations::PORTRAIT));
    assert!(!ScreenOrientations::NONE.contains(ScreenOrientations::PORTRAIT));
    assert!(ScreenOrientations::ALL.contains(landscape));
}

#[test]
fn a_size_at_least_as_wide_as_tall_is_landscape() {
    assert_eq!(orientation_of_size(1920, 1080), ScreenOrientation::LandscapeLeft);
    assert_eq!(orientation_of_size(600, 600), ScreenOrientation::LandscapeLeft);
    assert_eq!(orientation_of_size(599, 600), ScreenOrientation::Portrait);
    assert_eq!(orientation_of_size(1080, 1920), ScreenOrientation::Portrait);
}

#[test]
fn a_window_reads_the_reported_orientation_before_its_own_shape() {
    let mut state = WindowState {
        width: 1280,
        height: 720,
        ..WindowState::default()
    };
    assert_eq!(state.orientation(), ScreenOrientation::LandscapeLeft);
    state.width = 720;
    state.height = 1280;
    assert_eq!(state.orientation(), ScreenOrientation::Portrait);

    state.reported_orientation = Some(ScreenOrientation::LandscapeRight);
    assert_eq!(state.orientation(), ScreenOrientation::LandscapeRight);
    state.reported_orientation = Some(ScreenOrientation::PortraitUpsideDown);
    state.width = 1280;
    state.height = 720;
    assert_eq!(state.orientation(), ScreenOrientation::PortraitUpsideDown);
}

#[test]
fn a_new_window_reports_no_cutouts_and_every_orientation_allowed() {
    let state = WindowState::default();
    assert!(state.display_cutouts.is_empty());
    assert_eq!(state.reported_orientation, None);
    assert_eq!(state.allowed_orientations, ScreenOrientations::ALL);
}
