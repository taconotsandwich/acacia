use acacia_core::Color;
use acacia_editor_theme::viewport::GRID_3D_FADE_OUTER_FRACTION;
use acacia_mesh::cube_mesh;

use super::{
    EDITOR_GRID_BAR_PIECES, EDITOR_GRID_CANVAS_COLOR, EDITOR_GRID_MINOR_COLOR, EDITOR_GRID_X_AXIS_COLOR,
    EDITOR_GRID_Z_AXIS_COLOR, build_grid_mesh, channels,
};

/// The color's channels on the byte scale, and its alpha.
fn scaled(color: Color) -> [f32; 4] {
    [color.r() * 255.0, color.g() * 255.0, color.b() * 255.0, color.a()]
}

fn assert_scaled(color: Color, expected: [f32; 4]) {
    let actual = scaled(color);
    assert!(
        actual.iter().zip(expected).all(|(a, e)| (a - e).abs() < 1e-3),
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn grid_lines_are_their_tokens_composited_over_the_canvas() {
    // `--text` at 0.06, the X and Z axis colors at 0.75, over `--bg-canvas`.
    assert_scaled(EDITOR_GRID_MINOR_COLOR, [30.14, 31.08, 37.08, 1.0]);
    assert_scaled(EDITOR_GRID_X_AXIS_COLOR, [195.5, 84.75, 86.25, 1.0]);
    assert_scaled(EDITOR_GRID_Z_AXIS_COLOR, [85.25, 141.0, 197.25, 1.0]);
    assert_scaled(EDITOR_GRID_CANVAS_COLOR, [17.0, 18.0, 24.0, 1.0]);
}

#[test]
fn grid_lines_fade_into_the_canvas_over_the_outer_part() {
    let half = 10.0;
    let inner = half * (1.0 - GRID_3D_FADE_OUTER_FRACTION);
    let grid = build_grid_mesh(half, 5, 0.01);
    let bars = (5 * 4 + 2) * EDITOR_GRID_BAR_PIECES as usize;
    assert_eq!(grid.vertex_count(), bars * cube_mesh().vertex_count());
    assert_eq!(acacia_mesh::engine::colors(&grid).len(), grid.vertex_count());
    let line_colors = [
        EDITOR_GRID_MINOR_COLOR,
        EDITOR_GRID_X_AXIS_COLOR,
        EDITOR_GRID_Z_AXIS_COLOR,
    ]
    .map(channels);
    let (mut kept, mut faded) = (0, 0);
    for (position, color) in acacia_mesh::engine::positions(&grid)
        .iter()
        .zip(acacia_mesh::engine::colors(&grid))
    {
        let reach = position[0].abs().max(position[2].abs());
        if reach <= inner {
            assert!(line_colors.contains(color), "{position:?} {color:?}");
            kept += 1;
        } else if reach >= half - 1e-4 {
            let &[r, g, b, a] = color;
            assert_scaled(Color::new(r, g, b, a), scaled(EDITOR_GRID_CANVAS_COLOR));
            faded += 1;
        } else {
            assert!(!line_colors.contains(color), "{position:?} {color:?}");
        }
    }
    assert!(kept > 0 && faded > 0, "kept {kept}, faded {faded}");
    assert!(
        acacia_mesh::engine::positions(&grid)
            .iter()
            .all(|position| (position[0].abs() - 8.0).abs() > 1e-3),
        "bars break only at the inner edge and at the ends"
    );
}
