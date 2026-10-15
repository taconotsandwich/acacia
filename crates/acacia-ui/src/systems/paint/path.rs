use acacia_ui_layout::LayoutResult;
use acacia_ui_paint::UiPathVertex;
use lyon_tessellation::{
    path::{
        math::{point, vector, Point, Vector},
        Path,
    },
    BuffersBuilder, LineCap, LineJoin, StrokeOptions, StrokeTessellator, StrokeVertex,
    VertexBuffers,
};
use svgtypes::{SimplePathSegment, SimplifyingPathParser};

use super::{linear_rgba, MountedDom, NodeGeometry};

pub(super) fn bounds(vertices: &[UiPathVertex]) -> Option<[f32; 4]> {
    let first = vertices.first()?.position;
    let (mut min, mut max) = (first, first);
    for vertex in vertices {
        for axis in 0..2 {
            min[axis] = min[axis].min(vertex.position[axis]);
            max[axis] = max[axis].max(vertex.position[axis]);
        }
    }
    Some([min[0], min[1], max[0] - min[0], max[1] - min[1]])
}

pub(super) fn append_path(
    geometry: &mut NodeGeometry,
    view: MountedDom<'_>,
    idx: u32,
    layout: &LayoutResult,
    opacity: f32,
) {
    if view.node(idx).tag != "vector-path" {
        return;
    }
    let Some(data) = view.value(idx, "d") else {
        return;
    };
    let width = view
        .value(idx, "stroke-width")
        .unwrap_or("1")
        .parse::<f32>();
    let Ok(width) = width else { return };
    let color = linear_rgba(view.style(idx).color, opacity);
    match stroke_path(data, width, [layout.x, layout.y], color) {
        Ok(vertices) => geometry.path_vertices.extend(vertices),
        Err(error) => tracing::warn!(node = idx, %error, "invalid authored vector path"),
    }
}

/// `vector-path` paints an SVG path's stroke in CSS `color`, using local
/// coordinates and round caps/joins. CSS supplies its size, clipping and
/// transform; `d` and `stroke-width` are ordinary writable attribute slots.
fn stroke_path(
    data: &str,
    width: f32,
    origin: [f32; 2],
    color: [f32; 4],
) -> Result<Vec<UiPathVertex>, String> {
    if !width.is_finite() || width < 0.0 {
        return Err("stroke-width must be finite and nonnegative".into());
    }
    if width == 0.0 || color[3] <= 0.0 || data.trim().is_empty() {
        return Ok(Vec::new());
    }
    let path = parse_path(data)?;
    // Leave coverage pixels outside the stroke. They are transparent except
    // at its edge; the shader measures that edge after the canvas transform.
    let options = StrokeOptions::default()
        .with_line_width(width + 2.0)
        .with_line_cap(LineCap::Round)
        .with_line_join(LineJoin::Round)
        .with_tolerance(0.1);
    let mut mesh: VertexBuffers<[Point; 2], u32> = VertexBuffers::new();
    StrokeTessellator::new()
        .tessellate_path(
            &path,
            &options,
            &mut BuffersBuilder::new(&mut mesh, |vertex: StrokeVertex<'_, '_>| {
                [vertex.position(), vertex.position_on_path()]
            }),
        )
        .map_err(|error| error.to_string())?;
    let mut corners = Vec::with_capacity(mesh.indices.len());
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let triangle = triangle.map(|corner| mesh.vertices[corner as usize]);
        center_on_covered_path(triangle, options.line_width * 0.5, &mut corners);
    }
    Ok(corners
        .into_iter()
        .map(|[position, center]| UiPathVertex {
            position: [position.x + origin[0], position.y + origin[1]],
            center: [center.x + origin[0], center.y + origin[1]],
            color,
            radius: width * 0.5,
            padding: [0.0; 3],
        })
        .collect())
}

/// The shader covers a fragment by its distance to the interpolated center.
/// Lyon gives a join's vertices the join as their point on the path, but its
/// inner vertex lies where the edges' sides cross, away from the join along
/// both edges, so that distance grew along each edge and dropped it. Each
/// triangle's centers go onto the path line it covers: an edge's triangle
/// projects them onto that edge, and a join's inner triangle splits at the
/// join into one part per edge and the round part between them.
fn center_on_covered_path(triangle: [[Point; 2]; 3], half_width: f32, out: &mut Vec<[Point; 2]>) {
    let join = triangle[0][1];
    let end = triangle
        .iter()
        .map(|[_, center]| *center)
        .find(|center| *center != join);
    if let Some(end) = end {
        out.extend(triangle.map(|[position, _]| [position, on_line(position, join, end - join)]));
        return;
    }
    let inner = triangle
        .iter()
        .position(|[position, _]| (*position - join).length() > half_width * 1.001);
    let Some(inner) = inner else {
        out.extend(triangle);
        return;
    };
    let sides = [1, 2].map(|step| triangle[(inner + step) % 3][0]);
    for side in sides {
        let normal = side - join;
        let along = vector(-normal.y, normal.x);
        out.extend(
            [side, triangle[inner][0], join]
                .map(|position| [position, on_line(position, join, along)]),
        );
    }
    out.extend([sides[0], sides[1], join].map(|position| [position, join]));
}

fn on_line(position: Point, through: Point, along: Vector) -> Point {
    through + along * ((position - through).dot(along) / along.square_length())
}

fn parse_path(data: &str) -> Result<Path, String> {
    let mut builder = Path::builder();
    let mut open = false;
    let coordinate = |x: f64, y: f64| -> Result<Point, String> {
        let p = point(x as f32, y as f32);
        if !p.x.is_finite() || !p.y.is_finite() {
            Err("path coordinates must be finite".into())
        } else {
            Ok(p)
        }
    };
    for segment in SimplifyingPathParser::from(data) {
        match segment.map_err(|error| error.to_string())? {
            SimplePathSegment::MoveTo { x, y } => {
                if open {
                    builder.end(false);
                }
                builder.begin(coordinate(x, y)?);
                open = true;
            }
            SimplePathSegment::LineTo { x, y } => {
                builder.line_to(coordinate(x, y)?);
            }
            SimplePathSegment::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                builder.cubic_bezier_to(
                    coordinate(x1, y1)?,
                    coordinate(x2, y2)?,
                    coordinate(x, y)?,
                );
            }
            SimplePathSegment::Quadratic { x1, y1, x, y } => {
                builder.quadratic_bezier_to(coordinate(x1, y1)?, coordinate(x, y)?);
            }
            SimplePathSegment::ClosePath => {
                builder.end(true);
                open = false;
            }
        }
    }
    if open {
        builder.end(false);
    }
    Ok(builder.build())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubic_stroke_keeps_endpoints_color_width_and_round_caps() {
        let color = [0.2, 0.4, 0.6, 0.5];
        let vertices = stroke_path("M 0 0 C 40 0 60 80 100 80", 3.0, [10.0, 20.0], color).unwrap();
        assert!(vertices.len() > 12);
        assert_eq!(vertices.len() % 3, 0);
        assert!(vertices.iter().all(|v| v.color == color && v.radius == 1.5));
        assert!(vertices
            .iter()
            .any(|v| v.center == [10.0, 20.0] && v.position[0] < 10.0));
        assert!(vertices
            .iter()
            .any(|v| v.center == [110.0, 100.0] && v.position[0] > 110.0));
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
        assert!(vertices
            .iter()
            .all(|v| v.center[0] <= 40.1 || v.center[0] >= 79.9));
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
        assert!(stroke_path("M 0 0 L 1 1", 0.0, [0.0; 2], [1.0; 4])
            .unwrap()
            .is_empty());
    }
}
