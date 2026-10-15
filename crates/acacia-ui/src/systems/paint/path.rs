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
#[path = "../../tests/systems/paint/path/mod.rs"]
mod tests;
