use crate::presentation::{
    GameViewSettings, GameViewSize,
    game_view::{GameViewScale, GameViewTransform},
};
use crate::session::EditorSession;

#[test]
fn game_view_presets_include_aspects_and_fixed_sizes_and_default_to_free() {
    let sizes = GameViewSettings::sizes((640, 360));
    let labels: Vec<_> = sizes.into_iter().map(GameViewSize::label).collect();
    assert_eq!(
        labels,
        [
            "Free",
            "Player (640 x 360)",
            "16:9",
            "16:10",
            "4:3",
            "5:4",
            "21:9",
            "9:16",
            "1280 x 720",
            "1920 x 1080",
            "2560 x 1440",
            "3840 x 2160",
        ]
    );
    assert_eq!(GameViewSettings::default().size((640, 360)), Some(GameViewSize::Free));
}

#[test]
fn integer_fit_floors_scale_to_at_least_one_and_resets_pan() {
    assert_eq!(GameViewScale::IntegerFit.validate(), Ok(()));
    assert_eq!(GameViewTransform::integer_fit([1000.0, 600.0], (320, 180)), 3.0);
    assert_eq!(GameViewTransform::integer_fit([200.0, 120.0], (320, 180)), 1.0);

    let transform = GameViewTransform::new([1000.0, 600.0], (320, 180), GameViewScale::IntegerFit, [0.0; 2]);
    assert_eq!(transform.size, [960.0, 540.0]);
    assert_eq!(transform.offset, [20.0, 30.0]);
    assert_eq!(transform.pan, [0.0, 0.0]);

    let mut session = EditorSession::new();
    session.presentation_mut().game_view.pan = [24.0, -12.0];
    session.set_game_view_scale(GameViewScale::IntegerFit).unwrap();
    let snapshot = session.snapshot();
    assert_eq!(snapshot.presentation.game_view.scale, GameViewScale::IntegerFit);
    assert_eq!(snapshot.presentation.game_view.pan, [0.0, 0.0]);
}

#[test]
fn set_pixel_snap_2d_publishes_only_on_change() {
    let mut session = EditorSession::new();
    let handle = session.snapshot_handle();
    let initial = handle.version();
    assert!(!handle.read().snapshot.presentation.pixel_snap_2d);

    session.set_pixel_snap_2d(false);
    assert_eq!(handle.version(), initial);

    session.set_pixel_snap_2d(true);
    let enabled_version = handle.version();
    assert!(enabled_version > initial);
    assert!(handle.read().snapshot.presentation.pixel_snap_2d);

    session.set_pixel_snap_2d(true);
    assert_eq!(handle.version(), enabled_version);

    session.set_pixel_snap_2d(false);
    assert!(handle.version() > enabled_version);
    assert!(!handle.read().snapshot.presentation.pixel_snap_2d);
}
