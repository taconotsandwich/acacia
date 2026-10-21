use super::*;
use acacia_editor::presentation::GameViewSettings;

#[test]
fn every_game_view_preset_resolves_against_landscape_portrait_and_small_panels() {
    let sizes = GameViewSettings::sizes((640, 360));
    for (panel, expected) in [
        (
            (800, 600),
            [
                (800, 450),
                (800, 500),
                (800, 600),
                (750, 600),
                (800, 342),
                (337, 600),
            ],
        ),
        (
            (300, 800),
            [
                (300, 168),
                (300, 187),
                (300, 225),
                (300, 240),
                (300, 128),
                (300, 533),
            ],
        ),
        ((1, 1), [(1, 1); 6]),
    ] {
        let surface = Some(ViewportSurfaceMetrics {
            device_width: panel.0,
            device_height: panel.1,
        });
        assert_eq!(
            game_view_render_metrics(surface, sizes[0], 1.0)
                .unwrap()
                .size(),
            panel
        );
        assert_eq!(
            game_view_render_metrics(surface, sizes[1], 1.0)
                .unwrap()
                .size(),
            (640, 360)
        );
        for (index, size) in expected.into_iter().enumerate() {
            assert_eq!(
                game_view_render_metrics(surface, sizes[index + 2], 1.0)
                    .unwrap()
                    .size(),
                size
            );
        }
        for (index, size) in [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                game_view_render_metrics(surface, sizes[index + 8], 2.0)
                    .unwrap()
                    .size(),
                size
            );
        }
    }
    for size in sizes {
        assert!(game_view_render_metrics(None, size, 1.0).is_none());
    }
}
