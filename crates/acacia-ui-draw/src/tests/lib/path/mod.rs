use super::*;
use acacia_ui_api::UiFillRule;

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
    let vertices = stroke_path("M 20 20 a 10 10 0 0 1 20 0 m 40 0 l 10 0", 2.0, [0.0; 2], [1.0; 4]).unwrap();
    assert!(vertices.iter().any(|v| v.center[1] < 19.0));
    assert!(vertices.iter().any(|v| v.center[0] >= 80.0));
    assert!(vertices.iter().all(|v| v.center[0] <= 40.1 || v.center[0] >= 79.9));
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
            let offsets: Vec<f32> = interpolated(&vertices, point)
                .into_iter()
                .map(|(offset, _)| offset)
                .collect();
            assert!(!offsets.is_empty(), "{point:?} is outside the stroke");
            assert!(offsets.iter().all(|o| *o < 1e-3), "{point:?}: {offsets:?}");
        }
    }
}

/// The length of the offset from the interpolated center, and the
/// interpolated radius, in every triangle that holds `[x, y]`.
fn interpolated(vertices: &[UiPathVertex], [x, y]: [f32; 2]) -> Vec<(f32, f32)> {
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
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
            let radius = triangle.iter().zip(weights).map(|(v, w)| w * v.radius).sum();
            Some((offset[0].hypot(offset[1]), radius))
        })
        .collect()
}

#[test]
fn invalid_or_invisible_paths_cannot_reach_gpu() {
    assert!(stroke_path("M 0 0 L 1e99 0", 1.0, [0.0; 2], [1.0; 4]).is_err());
    assert!(stroke_path("M 0 0 C ?", 1.0, [0.0; 2], [1.0; 4]).is_err());
    assert!(stroke_path("M 0 0 L 1 1", f32::NAN, [0.0; 2], [1.0; 4]).is_err());
    assert!(stroke_path("M 0 0 L 1 1", 0.0, [0.0; 2], [1.0; 4]).unwrap().is_empty());
}

/// How much of the fill reaches `point`: the shader's coverage with the pixel
/// one local unit wide, summed over every triangle that holds it, so a point
/// covered twice reads as more than one. The point is nudged off the edges
/// triangles share, where it would be counted once for each side.
fn fill_coverage(vertices: &[UiPathVertex], [x, y]: [f32; 2]) -> f32 {
    interpolated(vertices, [x + 1e-3, y + 2e-3])
        .into_iter()
        .map(|(offset, radius)| (0.5 - (offset - radius)).clamp(0.0, 1.0))
        .sum()
}

/// Coverage at a point the nudge moves at most its own length nearer to or
/// further from the edge.
fn assert_coverage(vertices: &[UiPathVertex], point: [f32; 2], expected: f32) {
    let coverage = fill_coverage(vertices, point);
    assert!(
        (coverage - expected).abs() < 3e-3,
        "{point:?}: {coverage}, not {expected}"
    );
}

/// A square fills its inside solidly and only its inside, and its edge falls
/// off over half a pixel outside it rather than inside it.
#[test]
fn a_filled_square_covers_its_inside_once_and_softens_its_edge_outward() {
    let color = [0.2, 0.4, 0.6, 0.5];
    let square = "M 0 0 H 40 V 20 H 0 Z";
    let vertices = fill_path(square, UiFillRule::NonZero, [10.0, 20.0], color).unwrap();
    assert_eq!(vertices.len() % 3, 0);
    assert!(vertices.iter().all(|vertex| vertex.color == color));
    for point in [[11.0, 21.0], [30.0, 30.0], [49.0, 39.0], [10.5, 30.0]] {
        assert_eq!(fill_coverage(&vertices, point), 1.0, "{point:?} is inside");
    }
    assert_coverage(&vertices, [9.75, 30.0], 0.25);
    assert_coverage(&vertices, [30.0, 40.25], 0.25);
    for point in [[9.0, 30.0], [5.0, 5.0], [30.0, 41.0]] {
        assert_eq!(fill_coverage(&vertices, point), 0.0, "{point:?} is outside");
    }
}

/// A corner the outline turns away from is rounded, so the fringe does not
/// stop short of it.
#[test]
fn a_convex_corner_is_softened_round() {
    let square = "M 0 0 H 40 V 20 H 0 Z";
    let vertices = fill_path(square, UiFillRule::NonZero, [0.0; 2], [1.0; 4]).unwrap();
    // A quarter pixel from the corner, a third of the way round it: off the
    // edges' own fringes and off the line the rounding is split along.
    let (sin, cos) = 30f32.to_radians().sin_cos();
    assert_coverage(&vertices, [40.0 + 0.25 * sin, -0.25 * cos], 0.25);
}

/// A ring drawn as two squares turning the same way: nonzero keeps the middle,
/// even-odd leaves it out and softens the hole's edge into the hole.
#[test]
fn the_fill_rule_decides_whether_a_ring_has_a_hole() {
    let ring = "M 0 0 H 30 V 30 H 0 Z M 10 10 H 20 V 20 H 10 Z";
    let nonzero = fill_path(ring, UiFillRule::NonZero, [0.0; 2], [1.0; 4]).unwrap();
    let evenodd = fill_path(ring, UiFillRule::EvenOdd, [0.0; 2], [1.0; 4]).unwrap();
    assert_eq!(fill_coverage(&nonzero, [15.0, 15.0]), 1.0);
    assert_eq!(fill_coverage(&nonzero, [10.25, 15.0]), 1.0);
    assert_eq!(fill_coverage(&evenodd, [15.0, 15.0]), 0.0);
    assert_coverage(&evenodd, [10.25, 15.0], 0.25);
    assert_eq!(fill_coverage(&evenodd, [5.0, 15.0]), 1.0);
}

/// Curves are flattened, an open subpath is closed to be filled, and a
/// transparent fill or an empty path draws nothing.
#[test]
fn curves_and_open_subpaths_fill_and_nothing_fills_for_nothing() {
    let circle = "M 0 10 A 10 10 0 1 1 20 10 A 10 10 0 1 1 0 10";
    let circle = fill_path(circle, UiFillRule::NonZero, [0.0; 2], [1.0; 4]).unwrap();
    assert_eq!(fill_coverage(&circle, [10.0, 10.0]), 1.0);
    assert_eq!(fill_coverage(&circle, [10.0, 0.5]), 1.0);
    assert_eq!(fill_coverage(&circle, [1.0, 1.0]), 0.0, "outside the arc");
    let open = fill_path("M 0 0 L 20 0 L 20 20", UiFillRule::NonZero, [0.0; 2], [1.0; 4]).unwrap();
    assert_eq!(fill_coverage(&open, [15.0, 5.0]), 1.0, "closed back to the start");
    let clear = fill_path("M 0 0 H 4 V 4 Z", UiFillRule::NonZero, [0.0; 2], [0.0; 4]);
    assert!(clear.unwrap().is_empty());
    assert!(
        fill_path("  ", UiFillRule::NonZero, [0.0; 2], [1.0; 4])
            .unwrap()
            .is_empty()
    );
    let huge = fill_path("M 0 0 L 1e99 0 L 0 1 Z", UiFillRule::NonZero, [0.0; 2], [1.0; 4]);
    assert!(huge.is_err());
}

/// A subpath that draws its last edge back to where it started before closing
/// is the same polygon as one that closes there, so the corner it started at
/// is softened round like every other.
#[test]
fn a_subpath_that_returns_to_its_start_fills_like_one_that_closes_there() {
    let returning = fill_path("M 0 0 H 40 V 20 H 0 L 0 0 Z", UiFillRule::NonZero, [0.0; 2], [1.0; 4]).unwrap();
    let closing = fill_path("M 0 0 H 40 V 20 H 0 Z", UiFillRule::NonZero, [0.0; 2], [1.0; 4]).unwrap();
    // A quarter pixel off the start corner, a third of the way round it.
    let (sin, cos) = 30f32.to_radians().sin_cos();
    assert_coverage(&returning, [-0.25 * sin, -0.25 * cos], 0.25);
    for point in [[-0.25, 10.0], [20.0, -0.25], [-0.2, -0.1], [20.0, 10.0]] {
        assert_eq!(
            fill_coverage(&returning, point),
            fill_coverage(&closing, point),
            "{point:?}"
        );
    }
}

#[test]
fn stroke_linecap_and_linejoin_follow_web_geometry() {
    let line = parse_path("M 10 10 L 30 10").unwrap();
    let butt = stroke_parsed_path(
        &line,
        4.0,
        StrokeLinecap::Butt,
        StrokeLinejoin::Miter,
        [0.0; 2],
        [1.0; 4],
    )
    .unwrap();
    let butt_bounds = bounds(&butt).unwrap();
    assert!((butt_bounds[0] - 10.0).abs() < 0.05 && (butt_bounds[2] - 20.0).abs() < 0.05);

    let square = stroke_parsed_path(
        &line,
        4.0,
        StrokeLinecap::Square,
        StrokeLinejoin::Miter,
        [0.0; 2],
        [1.0; 4],
    )
    .unwrap();
    let square_bounds = bounds(&square).unwrap();
    assert!((square_bounds[0] - 8.0).abs() < 0.05 && (square_bounds[2] - 24.0).abs() < 0.05);

    let round = stroke_parsed_path(
        &line,
        4.0,
        StrokeLinecap::Round,
        StrokeLinejoin::Round,
        [0.0; 2],
        [1.0; 4],
    )
    .unwrap();
    assert!(round.iter().all(|v| (v.radius - 2.0).abs() < 1e-4));

    let corner = parse_path("M 0 0 L 20 0 L 20 20").unwrap();
    let miter = stroke_parsed_path(
        &corner,
        6.0,
        StrokeLinecap::Butt,
        StrokeLinejoin::Miter,
        [0.0; 2],
        [1.0; 4],
    )
    .unwrap();
    let bevel = stroke_parsed_path(
        &corner,
        6.0,
        StrokeLinecap::Butt,
        StrokeLinejoin::Bevel,
        [0.0; 2],
        [1.0; 4],
    )
    .unwrap();
    let miter_max_x = miter.iter().map(|v| v.position[0]).fold(f32::NEG_INFINITY, f32::max);
    let bevel_max_x = bevel.iter().map(|v| v.position[0]).fold(f32::NEG_INFINITY, f32::max);
    // Right-angle miter extends to 20 + 3 = 23 while bevel clips short along the diagonal.
    assert!((miter_max_x - 23.0).abs() < 0.05, "miter {miter_max_x}");
    assert!(bevel_max_x <= 23.01);
    assert!(miter.iter().any(|v| v.position[0] > 22.8 && v.position[1] < -2.8));
    assert!(!bevel.iter().any(|v| v.position[0] > 22.8 && v.position[1] < -2.8));
}
