use acacia_ui_layout::LayoutResult;
use acacia_ui_paint::UiPathVertex;
use acacia_ui_style::FillRule;
use lyon_tessellation::{
    BuffersBuilder, FillOptions, FillTessellator, FillVertex, LineCap, LineJoin, StrokeOptions,
    StrokeTessellator, StrokeVertex, VertexBuffers,
    path::{
        Path, PathEvent,
        iterator::PathIterator,
        math::{Point, Vector, point, vector},
    },
};
use svgtypes::{SimplePathSegment, SimplifyingPathParser};

use super::{MountedDom, NodeGeometry, linear_rgba};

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
    let style = view.style(idx);
    let origin = [layout.x, layout.y];
    let fill = linear_rgba(style.fill, opacity);
    let color = linear_rgba(style.color, opacity);
    let painted = fill_path(data, style.fill_rule, origin, fill).and_then(|mut vertices| {
        vertices.extend(stroke_path(data, width, origin, color)?);
        Ok(vertices)
    });
    match painted {
        Ok(vertices) => geometry.path_vertices.extend(vertices),
        Err(error) => tracing::warn!(node = idx, %error, "invalid authored vector path"),
    }
}

/// How far a flattened curve may stray from the curve it stands for, in local
/// pixels: a tenth of a pixel, closer than coverage can show.
const PATH_TOLERANCE: f32 = 0.1;

/// `vector-path` paints an SVG path's stroke in CSS `color` over its fill,
/// using local coordinates and round caps/joins. CSS supplies its size,
/// clipping and transform; `d` and `stroke-width` are ordinary writable
/// attribute slots.
pub(super) fn stroke_path(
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
        .with_tolerance(PATH_TOLERANCE);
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

/// How far the fill's coverage fringe reaches past its edge, in local pixels.
/// Coverage falls from half at the edge to none half a pixel out, so one pixel
/// leaves room for the canvas to scale the path down to half its size.
const FILL_FRINGE: f32 = 1.0;

/// How far either side of an edge its two sides are sampled to decide which
/// one the fill rule puts inside.
const SIDE_PROBE: f32 = 0.01;

/// `vector-path` paints the inside of its path in CSS `fill`, by CSS
/// `fill-rule`, under its stroke. The tessellated inside is fully covered; the
/// edge gets a fringe outside it whose coverage the shader measures as it
/// measures a stroke's, so the fill is antialiased without overlapping itself
/// and a translucent fill stays even up to its edge.
pub(super) fn fill_path(
    data: &str,
    rule: FillRule,
    origin: [f32; 2],
    color: [f32; 4],
) -> Result<Vec<UiPathVertex>, String> {
    if color[3] <= 0.0 || data.trim().is_empty() {
        return Ok(Vec::new());
    }
    fill_contours(&flatten(&parse_path(data)?), rule, origin, color)
}

/// The fill of the closed polygons `contours`, as `fill_path` paints it.
pub(super) fn fill_contours(
    contours: &[Vec<Point>],
    rule: FillRule,
    origin: [f32; 2],
    color: [f32; 4],
) -> Result<Vec<UiPathVertex>, String> {
    // The inside and its fringe share the flattened outline, so they meet
    // along the same edges and neither leaves a crack for the other.
    let mut outline = Path::builder();
    for contour in contours {
        outline.begin(contour[0]);
        for point in &contour[1..] {
            outline.line_to(*point);
        }
        outline.end(true);
    }
    let options = FillOptions::tolerance(PATH_TOLERANCE).with_fill_rule(match rule {
        FillRule::NonZero => lyon_tessellation::FillRule::NonZero,
        FillRule::EvenOdd => lyon_tessellation::FillRule::EvenOdd,
    });
    let mut mesh: VertexBuffers<Point, u32> = VertexBuffers::new();
    FillTessellator::new()
        .tessellate_path(
            &outline.build(),
            &options,
            &mut BuffersBuilder::new(&mut mesh, |vertex: FillVertex<'_>| vertex.position()),
        )
        .map_err(|error| error.to_string())?;
    let vertex = |position: Point, center: Point, radius: f32| UiPathVertex {
        position: [position.x + origin[0], position.y + origin[1]],
        center: [center.x + origin[0], center.y + origin[1]],
        color,
        radius,
        padding: [0.0; 3],
    };
    // A vertex on its own center with a positive radius is covered wherever
    // it is interpolated: the inside is solid up to its edge.
    let mut vertices: Vec<UiPathVertex> = mesh
        .indices
        .iter()
        .map(|index| {
            let position = mesh.vertices[*index as usize];
            vertex(position, position, 1.0)
        })
        .collect();
    fringe(contours, rule, &mut |position, center| {
        vertices.push(vertex(position, center, 0.0));
    });
    Ok(vertices)
}

/// Every subpath of `path` as a closed polygon, flattened at the stroke's
/// tolerance. A fill closes an open subpath, and one that encloses nothing
/// is left out.
pub(super) fn flatten(path: &Path) -> Vec<Vec<Point>> {
    let mut contours = Vec::new();
    let mut contour = Vec::new();
    for event in path.iter().flattened(PATH_TOLERANCE) {
        match event {
            PathEvent::Begin { at } => contour = vec![at],
            PathEvent::Line { to, .. } => contour.push(to),
            PathEvent::End { .. } => {
                if contour.len() > 1 && contour.first() == contour.last() {
                    contour.pop();
                }
                if contour.len() > 2 {
                    contours.push(std::mem::take(&mut contour));
                }
            }
            PathEvent::Quadratic { .. } | PathEvent::Cubic { .. } => {
                unreachable!("a flattened path has only lines")
            }
        }
    }
    contours
}

/// The fringe outside every edge, each corner it turns away from rounded,
/// emitted as triangle corners with the point on the edge each one measures
/// its coverage from.
fn fringe(contours: &[Vec<Point>], rule: FillRule, emit: &mut impl FnMut(Point, Point)) {
    for contour in contours {
        let count = contour.len();
        // The side of each edge the fill leaves empty, or `None` for an edge
        // with the fill on both sides or neither, which has no edge to soften.
        let outward: Vec<Option<Vector>> = (0..count)
            .map(|at| {
                let (from, to) = (contour[at], contour[(at + 1) % count]);
                let along = to - from;
                if along.square_length() <= f32::EPSILON {
                    return None;
                }
                let normal = vector(-along.y, along.x).normalize();
                let middle = from.lerp(to, 0.5);
                let inside = |point| covers(contours, rule, point);
                match (
                    inside(middle + normal * SIDE_PROBE),
                    inside(middle - normal * SIDE_PROBE),
                ) {
                    (false, true) => Some(normal),
                    (true, false) => Some(-normal),
                    _ => None,
                }
            })
            .collect();
        for at in 0..count {
            let (from, to) = (contour[at], contour[(at + 1) % count]);
            if let Some(out) = outward[at] {
                let reach = out * FILL_FRINGE;
                for [position, center] in [
                    [from, from],
                    [to, to],
                    [to + reach, to],
                    [from, from],
                    [to + reach, to],
                    [from + reach, from],
                ] {
                    emit(position, center);
                }
            }
            let next = (at + 1) % count;
            let (Some(before), Some(after)) = (outward[at], outward[next]) else {
                continue;
            };
            // Where the outline turns away from its outside, the two edges'
            // fringes part and leave a wedge between them; where it turns
            // towards it they already overlap.
            let turn = contour[(next + 1) % count] - to;
            if turn.dot(before) >= 0.0 {
                continue;
            }
            let middle = (before + after)
                .try_normalize()
                .unwrap_or_else(|| (to - from).normalize());
            for [first, second] in [[before, middle], [middle, after]] {
                for position in [to, to + first * FILL_FRINGE, to + second * FILL_FRINGE] {
                    emit(position, to);
                }
            }
        }
    }
}

/// Whether `rule` puts `point` inside the polygons `contours`.
fn covers(contours: &[Vec<Point>], rule: FillRule, point: Point) -> bool {
    let mut winding = 0i32;
    for contour in contours {
        for at in 0..contour.len() {
            let (from, to) = (contour[at], contour[(at + 1) % contour.len()]);
            let side = (to - from).cross(point - from);
            if from.y <= point.y {
                if to.y > point.y && side > 0.0 {
                    winding += 1;
                }
            } else if to.y <= point.y && side < 0.0 {
                winding -= 1;
            }
        }
    }
    match rule {
        FillRule::NonZero => winding != 0,
        FillRule::EvenOdd => winding % 2 != 0,
    }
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

pub(super) fn parse_path(data: &str) -> Result<Path, String> {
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
