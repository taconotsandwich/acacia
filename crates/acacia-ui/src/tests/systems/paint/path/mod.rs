use super::*;

#[test]
fn cubic_stroke_keeps_endpoints_color_width_and_round_caps() {
    let color = [0.2, 0.4, 0.6, 0.5];
    let vertices = stroke_path("M 0 0 C 40 0 60 80 100 80", 3.0, [10.0, 20.0], color).unwrap();
    assert!(vertices.len() > 12);
    assert_eq!(vertices.len() % 3, 0);
    assert!(vertices.iter().all(|v| v.color == color && v.radius == 1.5));
    assert!(
        vertices
            .iter()
            .any(|v| v.center == [10.0, 20.0] && v.position[0] < 10.0)
    );
    assert!(
        vertices
            .iter()
            .any(|v| v.center == [110.0, 100.0] && v.position[0] > 110.0)
    );
}

#[test]
fn relative_arcs_and_separate_subpaths_are_stroked() {
    let vertices = stroke_path(
        "M 20 20 a 10 10 0 0 1 20 0 m 40 0 l 10 0",
        2.0,
        [0.0; 2],
        [1.0; 4],
    )
    .unwrap();
    assert!(vertices.iter().any(|v| v.center[1] < 19.0));
    assert!(vertices.iter().any(|v| v.center[0] >= 80.0));
    assert!(
        vertices
            .iter()
            .all(|v| v.center[0] <= 40.1 || v.center[0] >= 79.9)
    );
}

/// The shader covers a fragment by the length of its offset from the
/// interpolated center, so on the path itself that length must be zero in
/// every triangle, also next to a sharp join.
#[test]
fn interpolated_offsets_vanish_along_every_edge_of_a_sharp_shape() {
    let corners = [[4.0, 44.0], [44.0, 44.0], [24.0, 4.0]];
    let vertices = stroke_path("M 4 44 L 44 44 L 24 4 Z", 2.0, [8.0; 2], [1.0; 4]).unwrap();
    for edge in 0..3 {
        let (from, to) = (corners[edge], corners[(edge + 1) % 3]);
        for step in 0..=20 {
            let t = step as f32 / 20.0;
            let point = [0, 1].map(|axis| 8.0 + from[axis] + (to[axis] - from[axis]) * t);
            let offsets = interpolated_offsets(&vertices, point);
            assert!(!offsets.is_empty(), "{point:?} is outside the stroke");
            assert!(offsets.iter().all(|o| *o < 1e-3), "{point:?}: {offsets:?}");
        }
    }
}

fn interpolated_offsets(vertices: &[UiPathVertex], [x, y]: [f32; 2]) -> Vec<f32> {
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
    };
    vertices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|triangle| {
            let [a, b, c] = [0, 1, 2].map(|i| triangle[i].position);
            let area = cross(a, b, c);
            if area.abs() < 1e-6 {
                return None;
            }
            let weights = [
                cross([x, y], b, c) / area,
                cross(a, [x, y], c) / area,
                cross(a, b, [x, y]) / area,
            ];
            if weights.iter().any(|w| *w < -1e-4) {
                return None;
            }
            let offset = [0, 1].map(|axis| {
                triangle
                    .iter()
                    .zip(weights)
                    .map(|(v, w)| w * (v.position[axis] - v.center[axis]))
                    .sum::<f32>()
            });
            Some(offset[0].hypot(offset[1]))
        })
        .collect()
}

#[test]
fn invalid_or_invisible_paths_cannot_reach_gpu() {
    assert!(stroke_path("M 0 0 L 1e99 0", 1.0, [0.0; 2], [1.0; 4]).is_err());
    assert!(stroke_path("M 0 0 C ?", 1.0, [0.0; 2], [1.0; 4]).is_err());
    assert!(stroke_path("M 0 0 L 1 1", f32::NAN, [0.0; 2], [1.0; 4]).is_err());
    assert!(
        stroke_path("M 0 0 L 1 1", 0.0, [0.0; 2], [1.0; 4])
            .unwrap()
            .is_empty()
    );
}
