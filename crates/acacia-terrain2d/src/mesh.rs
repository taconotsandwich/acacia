//! The mesh a Terrain2D draws: a textured fill, strips of edge sprites
//! chosen by the outline's angle, and corner quads.
//!
//! [`ShapeMesh::build`] is pure: it reads the spline, its point styles, the
//! settings, the profile and the profile's loaded sprites, and returns local-space
//! geometry. Texture coordinates are in texels (atlas pixels for edges and
//! corners, `position * fill_pixels_per_unit` for the fill); the renderer
//! divides them by the bound texture's size, so the mesh does not need the
//! textures to be resident.

use acacia_core::engine::ToGlam;
use acacia_core::{AssetId, Rect};
use acacia_loader::Handle;
use acacia_render2d::Sprite;
use acacia_spline::engine::spline2d_segment;
use acacia_spline::{Spline2D, SplineData};
use glam::Vec2;

use super::ShapePointStyle;
use super::corners::place_corners;
use super::edges::build_edges;
use super::fill::build_fill;
use super::outline::{clamp_detail, counterclockwise, drawn_segment_count, is_straight, reversed_order};
use super::profile::ShapeProfile;

/// The default samples per curved segment.
pub const DEFAULT_SPLINE_DETAIL: u32 = 16;
/// The default turn, in radians, above which a corner sprite may be placed.
pub const DEFAULT_CORNER_ANGLE_THRESHOLD: f32 = core::f32::consts::FRAC_PI_6;
/// The default fill texels per world unit.
pub const DEFAULT_FILL_PIXELS_PER_UNIT: f32 = 100.0;

/// The longest a mitred joint normal may grow, as a multiple of the strip
/// thickness.
const MAX_MITRE: f32 = 2.0;
/// Samples closer than this are merged.
const MERGE_DISTANCE_SQUARED: f32 = 1e-12;

/// The Terrain2D settings the mesh depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeMeshSettings {
    /// Samples per curved segment, clamped to the outline's detail range.
    pub spline_detail: u32,
    /// The turn, in radians, a joint must exceed to take a corner sprite.
    pub corner_angle_threshold: f32,
    /// Fill texels per world unit.
    pub fill_pixels_per_unit: f32,
    /// One stretched edge sprite copy per run instead of tiled copies.
    pub stretch_uv: bool,
}

impl Default for ShapeMeshSettings {
    fn default() -> Self {
        Self {
            spline_detail: DEFAULT_SPLINE_DETAIL,
            corner_angle_threshold: DEFAULT_CORNER_ANGLE_THRESHOLD,
            fill_pixels_per_unit: DEFAULT_FILL_PIXELS_PER_UNIT,
            stretch_uv: false,
        }
    }
}

/// One mesh vertex in the shape's local space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeVertex {
    pub position: Vec2,
    /// Texture coordinate in texels of the batch's texture.
    pub uv: Vec2,
    /// The local direction the texture's +u runs in, for normal maps.
    pub tangent: Vec2,
    /// The local direction of the normal map's upward axis.
    pub bitangent: Vec2,
}

/// Edge or corner geometry that draws with one sprite atlas.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeEdgeBatch {
    /// The angle range's draw order. Corner batches carry the highest edge
    /// order, so a stable sort by order keeps them after the edges.
    pub order: i32,
    /// The atlas whose texture the batch samples.
    pub atlas: AssetId,
    pub normal_map: Option<AssetId>,
    pub vertices: Vec<ShapeVertex>,
    pub indices: Vec<u32>,
}

/// The geometry of one Terrain2D, in draw order: the fill, then the edge
/// batches by ascending order, then the corner batches.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeMesh {
    pub fill_vertices: Vec<ShapeVertex>,
    pub fill_indices: Vec<u32>,
    pub edge_batches: Vec<ShapeEdgeBatch>,
    /// The local bounds of every vertex; zero for an empty mesh.
    pub bounds: Rect,
}

impl Default for ShapeMesh {
    fn default() -> Self {
        Self {
            fill_vertices: Vec::new(),
            fill_indices: Vec::new(),
            edge_batches: Vec::new(),
            bounds: Rect::ZERO,
        }
    }
}

impl ShapeMesh {
    /// Builds the mesh of the shape `spline` outlines, a closed spline giving a filled
    /// shape and an open one a line without fill or end corners. A point without a
    /// style in `point_styles` draws with the default style. `sprites` resolves a
    /// sprite asset to its loaded data; a sprite it cannot resolve is left out.
    pub fn build<'a>(
        spline: &Spline2D,
        point_styles: &SplineData<ShapePointStyle>,
        settings: &ShapeMeshSettings,
        profile: &ShapeProfile,
        sprites: impl Fn(AssetId) -> Option<&'a Sprite>,
    ) -> Self {
        let Some(outline) = FlatOutline::new(spline, point_styles, settings, profile) else {
            return Self::default();
        };
        let frame = |handle: &Handle<Sprite>| sprites(handle.id()).and_then(SpriteFrame::of);

        let mut mesh = Self::default();
        let fill_scale = settings.fill_pixels_per_unit;
        if outline.closed && profile.fill.texture.is_some() && fill_scale.is_finite() && fill_scale > 0.0 {
            (mesh.fill_vertices, mesh.fill_indices) = build_fill(&outline, profile.fill.offset, fill_scale);
        }
        let corners = place_corners(&outline, settings.corner_angle_threshold, profile, &frame);
        mesh.edge_batches = build_edges(&outline, &corners, profile, settings.stretch_uv, &frame);
        mesh.bounds = bounds_of(
            mesh.fill_vertices
                .iter()
                .chain(mesh.edge_batches.iter().flat_map(|batch| &batch.vertices)),
        );
        mesh
    }

    /// Whether the mesh draws nothing.
    pub fn is_empty(&self) -> bool {
        self.fill_indices.is_empty() && self.edge_batches.iter().all(|batch| batch.indices.is_empty())
    }
}

/// The parts of a loaded sprite the mesh reads.
#[derive(Debug, Clone, Copy)]
pub(super) struct SpriteFrame {
    pub atlas: AssetId,
    pub normal_map: Option<AssetId>,
    /// The sprite's rect in atlas texels, `+y` down.
    pub rect: Rect,
    /// Normalized over the rect, `y = 0` at the bottom.
    pub pivot: Vec2,
    /// World size at height 1.
    pub size: Vec2,
}

impl SpriteFrame {
    fn of(sprite: &Sprite) -> Option<Self> {
        let ppu = sprite.pixels_per_unit();
        let size = sprite.rect().size();
        let usable = ppu.is_finite() && ppu > 0.0 && size.x > 0.0 && size.y > 0.0;
        usable.then(|| Self {
            atlas: sprite.atlas().id(),
            #[cfg(feature = "render-2d")]
            normal_map: acacia_render2d::engine::sprite_normal_map(sprite).map(Handle::id),
            #[cfg(not(feature = "render-2d"))]
            normal_map: None,
            rect: sprite.rect(),
            pivot: sprite.pivot().to_glam(),
            size: (size / ppu).to_glam(),
        })
    }
}

/// Resolves a sprite handle to the frame the mesh draws.
pub(super) type FrameLookup<'f> = dyn Fn(&Handle<Sprite>) -> Option<SpriteFrame> + 'f;

/// One segment of the winding-normalized outline, flattened.
#[derive(Debug, Clone)]
pub(super) struct FlatSegment {
    /// Samples from the start point to the end point, both included, with
    /// coincident samples merged. A zero-length segment has one sample.
    pub samples: Vec<Vec2>,
    /// The edge thickness scale at each sample.
    pub heights: Vec<f32>,
    /// The angle range the chord's outer normal falls in, if any.
    pub range: Option<usize>,
    /// The authored starting point's variant, retained when travel reverses.
    pub sprite_variant: i32,
}

impl FlatSegment {
    /// The direction the segment leaves its start point in.
    pub fn first_direction(&self) -> Option<Vec2> {
        (self.samples.len() > 1).then(|| (self.samples[1] - self.samples[0]).normalize())
    }

    /// The direction the segment reaches its end point in.
    pub fn last_direction(&self) -> Option<Vec2> {
        let n = self.samples.len();
        (n > 1).then(|| (self.samples[n - 1] - self.samples[n - 2]).normalize())
    }
}

/// One point of the outline in outline order, with its style.
#[derive(Debug, Clone, Copy)]
pub(super) struct OutlinePoint {
    pub position: Vec2,
    pub style: ShapePointStyle,
}

/// The outline as the mesh builders read it: counterclockwise when closed,
/// one [`FlatSegment`] per shape segment.
#[derive(Debug, Clone)]
pub(super) struct FlatOutline {
    pub closed: bool,
    /// The points in outline order (reversed when the winding was).
    pub points: Vec<OutlinePoint>,
    pub segments: Vec<FlatSegment>,
}

impl FlatOutline {
    fn new(
        spline: &Spline2D,
        point_styles: &SplineData<ShapePointStyle>,
        settings: &ShapeMeshSettings,
        profile: &ShapeProfile,
    ) -> Option<Self> {
        let count = drawn_segment_count(spline);
        if count == 0 {
            return None;
        }
        let detail = clamp_detail(settings.spline_detail);
        let reversed = counterclockwise(spline, detail);
        let point_count = spline.points().len();
        let order: Vec<usize> = if reversed.is_some() {
            reversed_order(point_count).collect()
        } else {
            (0..point_count).collect()
        };
        let points: Vec<OutlinePoint> = order
            .iter()
            .map(|&index| OutlinePoint {
                position: spline.points()[index].position.to_glam(),
                style: point_styles.get(index).copied().unwrap_or_default(),
            })
            .collect();
        let path = reversed.as_ref().unwrap_or(spline);
        let closed = spline.closed();
        let segments = (0..count)
            .map_while(|segment| spline2d_segment(path, segment).map(|curve| (segment, curve)))
            .map(|(segment, curve)| {
                let (start, end) = (&points[segment], &points[(segment + 1) % point_count]);
                let steps = if is_straight(path, segment) { 1 } else { detail };
                let mut samples = vec![start.position];
                let mut heights = vec![start.style.height];
                for step in 1..=steps {
                    let t = step as f32 / steps as f32;
                    let (position, height) = if step == steps {
                        (end.position, end.style.height)
                    } else {
                        (
                            curve.value(t).to_glam(),
                            start.style.height + (end.style.height - start.style.height) * t,
                        )
                    };
                    let last = samples.len() - 1;
                    if samples[last].distance_squared(position) > MERGE_DISTANCE_SQUARED {
                        samples.push(position);
                        heights.push(height);
                    } else if step == steps && last > 0 {
                        samples[last] = position;
                        heights[last] = height;
                    }
                }
                let chord = end.position - start.position;
                let range = (samples.len() > 1 && chord.length_squared() > MERGE_DISTANCE_SQUARED)
                    .then(|| outer_normal_angle(outer_normal(chord, closed)))
                    .and_then(|degrees| profile.range_index_for_angle(degrees));
                // A reversed segment runs from the authored segment's end to its start,
                // so the authored start, whose variant the segment draws, is its end.
                let authored_start = if reversed.is_some() { end } else { start };
                FlatSegment {
                    samples,
                    heights,
                    range,
                    sprite_variant: authored_start.style.sprite_variant,
                }
            })
            .collect();
        Some(Self {
            closed,
            points,
            segments,
        })
    }

    /// The segment before `segment`, if there is one.
    pub fn previous(&self, segment: usize) -> Option<usize> {
        match (segment, self.closed) {
            (0, false) => None,
            (0, true) => Some(self.segments.len() - 1),
            _ => Some(segment - 1),
        }
    }

    /// The segment after `segment`, if there is one.
    pub fn next(&self, segment: usize) -> Option<usize> {
        let next = segment + 1;
        match (next == self.segments.len(), self.closed) {
            (true, false) => None,
            (true, true) => Some(0),
            _ => Some(next),
        }
    }

    /// The point segment `segment` ends at.
    pub fn end_point(&self, segment: usize) -> usize {
        (segment + 1) % self.points.len()
    }
}

/// The unit outer normal of travel direction `direction`: the right-hand
/// normal on a counterclockwise closed outline, the left-hand one on an open
/// outline (a ground line drawn left to right faces up).
pub(super) fn outer_normal(direction: Vec2, closed: bool) -> Vec2 {
    let normal = if closed {
        Vec2::new(direction.y, -direction.x)
    } else {
        Vec2::new(-direction.y, direction.x)
    };
    normal.normalize_or_zero()
}

/// The direction of travel whose outer normal is `normal`.
pub(super) fn travel_direction(normal: Vec2, closed: bool) -> Vec2 {
    if closed {
        Vec2::new(-normal.y, normal.x)
    } else {
        Vec2::new(normal.y, -normal.x)
    }
}

/// The angle of an outer normal in degrees: 0 is up, counterclockwise
/// positive, in `(-180, 180]`.
pub(super) fn outer_normal_angle(normal: Vec2) -> f32 {
    let degrees = (-normal.x).atan2(normal.y).to_degrees();
    if degrees <= -180.0 { 180.0 } else { degrees }
}

/// The joint normal between two unit normals: along their bisector, long
/// enough that both sides keep their thickness, at most [`MAX_MITRE`].
pub(super) fn mitre(a: Vec2, b: Vec2) -> Vec2 {
    let Some(bisector) = (a + b).try_normalize() else {
        return a;
    };
    bisector / bisector.dot(a).max(1.0 / MAX_MITRE)
}

/// The tightest rect around `vertices`, or zero when there are none.
fn bounds_of<'v>(vertices: impl Iterator<Item = &'v ShapeVertex>) -> Rect {
    vertices
        .map(|vertex| vertex.position)
        .fold(None, |bounds: Option<Rect>, p| {
            Some(bounds.map_or(acacia_core::engine::rect_between(p, p), |b| {
                acacia_core::engine::rect_between(b.min().to_glam().min(p), b.max().to_glam().max(p))
            }))
        })
        .unwrap_or(Rect::ZERO)
}

#[cfg(test)]
#[path = "tests/terrain2d_mesh/mod.rs"]
mod tests;
