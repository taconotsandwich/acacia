use crate::presentation::{GameViewSettings, GameViewSize};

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
    assert_eq!(
        GameViewSettings::default().size((640, 360)),
        Some(GameViewSize::Free)
    );
}
