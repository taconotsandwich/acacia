//! Editor brush gizmo: a circle of line segments draped over the
//! terrain surface so authors can see where the next sculpt / paint /
//! hole stroke will land.
//!
//! Spec the design notes §8 ("Authoring (Editor Tools)") calls for an
//! `ImmediateDrawQueue` gizmo: a projected ring at the brush radius,
//! a fainter inner ring at the falloff knee, and (optionally) a small
//! `+Y` axis tick at the brush centre for orientation. Each ring
//! segment endpoint samples the live terrain height so the ring drapes
//! over hills and dips rather than slicing through them.
//!
//! ## Architecture
//!
//! The gizmo emits line segments through a [`GizmoSink`] trait rather
//! than calling [`acacia_render::ImmediateDrawQueue`] directly. This
//! keeps the terrain crate's authoring layer testable without spinning
//! up a render-graph fixture and lets the Slint / C# editor route the
//! same draw calls to whatever overlay surface it prefers (a Skia
//! 2D canvas, a separate gizmo pass, etc.). The blanket impl on
//! [`acacia_render::ImmediateDrawQueue`] keeps the production path
//! one line of glue.
//!
//! ## Example
//!
//! ```ignore
//! use acacia_render::ImmediateDrawQueue;
//! use acacia_terrain::authoring::{BrushFalloff, BrushGizmo};
//! use acacia_terrain::{Terrain3D, TerrainData, TileSampleData};
//! use glam::{UVec2, Vec2};
//!
//! // Editor tool update loop:
//! fn draw_brush_preview(
//!     terrain: &Terrain3D,
//!     terrain_data: &TerrainData,
//!     cursor_xz: Vec2,
//!     queue: &mut ImmediateDrawQueue,
//! ) {
//!     let gizmo = BrushGizmo {
//!         position: cursor_xz,
//!         radius: 8.0,
//!         falloff: BrushFalloff::Smooth,
//!         inner_radius: Some(4.0),
//!     };
//!     // Pale yellow ring, transparent so the terrain texture shows
//!     // through.
//!     let color = [1.0, 0.9, 0.3, 0.8];
//!     gizmo.draw(terrain, terrain_data, queue, color, |_coord| {
//!         // Wire up the active-tile lookup here; in the engine this
//!         // is `collect_active_tile_data(world, terrain_entity)`.
//!         None::<TileSampleData<'_>>
//!     });
//! }
//! ```

use glam::{UVec2, Vec2, Vec3};

use crate::authoring::brush::BrushFalloff;
use crate::components::Terrain3D;
use crate::data::TerrainData;
use crate::hole_mask::HOLE_SENTINEL_HEIGHT;
use crate::query::{sample_terrain_height_world_xz, TileSampleData};

/// Number of line segments used to tessellate each ring. 64 keeps the
/// circle visually smooth at any reasonable editor camera distance
/// (each segment subtends ~5.6° of arc) while staying well inside the
/// per-frame budget for an immediate-mode draw queue.
pub const RING_SEGMENTS: u32 = 64;

/// World-space height offset applied to every projected ring vertex so
/// the wireframe sits a hair above the rendered terrain mesh. Without
/// this nudge the ring z-fights the terrain shader at glancing angles.
const RING_LIFT_Y: f32 = 0.05;

/// Length of the optional `+Y` orientation tick drawn at the brush
/// centre, in world units. Half a metre is roughly knee-high on the
/// spec's character-controller — long enough to read in the viewport
/// without colliding with the inner ring at small radii.
const CENTRE_TICK_LENGTH: f32 = 0.5;

/// Sink for line-segment draw calls produced by [`BrushGizmo::draw`].
///
/// The terrain authoring layer is intentionally renderer-agnostic; this
/// trait lets the gizmo emit segments into anything that can collect
/// them, including a test-only `Vec` and the production
/// [`acacia_render::ImmediateDrawQueue`]. Implementing
/// `GizmoSink` for a new render path is a single forwarding method.
pub trait GizmoSink {
    /// Push a single line segment with one colour applied to both
    /// endpoints. Coordinates are world-space; the colour is RGBA in
    /// `[0, 1]` (matching the immediate-draw queue convention).
    fn line(&mut self, p0: Vec3, p1: Vec3, color: [f32; 4]);
}

#[cfg(feature = "runtime-render")]
impl GizmoSink for acacia_render::ImmediateDrawQueue {
    fn line(&mut self, p0: Vec3, p1: Vec3, color: [f32; 4]) {
        self.push_line(p0.to_array(), p1.to_array(), color);
    }
}

/// Editor preview of a brush footprint, ready to be drawn to a
/// [`GizmoSink`]. Holds only the visualisation parameters the editor
/// inspector binds; the gizmo does not own the brush state itself
/// (a `TerrainBrush` carries the strength + shape; the gizmo only
/// needs the geometry).
///
/// Spec the design notes §8 calls for the gizmo to follow the cursor in
/// world space and to project onto the live terrain so the ring drapes
/// over hills. [`BrushGizmo::draw`] does exactly that.
#[derive(Debug, Clone, PartialEq)]
pub struct BrushGizmo {
    /// World-space XZ position of the brush centre. Y is sampled from
    /// the terrain at draw time, not stored.
    pub position: Vec2,
    /// Outer brush radius in world metres. Mirrors
    /// [`crate::authoring::TerrainBrush::radius`].
    pub radius: f32,
    /// Falloff curve carried purely for documentation in the inspector
    /// (the geometry of the outer ring depends only on `radius`). When
    /// the editor wants to visualise the falloff knee it sets
    /// [`Self::inner_radius`] to the curve's "full-strength" boundary.
    pub falloff: BrushFalloff,
    /// Optional inner radius for a fainter / dashed companion ring
    /// showing where the falloff transitions from "full strength" to
    /// "fading off". `None` suppresses the inner ring entirely (useful
    /// for [`BrushFalloff::Constant`] cookie-cutter brushes where the
    /// inner ring would simply duplicate the outer).
    pub inner_radius: Option<f32>,
}

impl BrushGizmo {
    /// Tessellate the brush footprint into ring segments and emit each
    /// segment to `sink` with its Y projected onto the live terrain.
    ///
    /// `terrain` + `terrain_data` are read for `grid_size`,
    /// `tile_world_size`, `world_origin_xz`, and `height_range`. The
    /// `tile_lookup` closure mirrors the internal terrain sampler's
    /// tile lookup shape — return the
    /// [`TileSampleData`] for the requested tile or `None` if the tile
    /// is not currently streamed in. (A `None` return draws the
    /// segment endpoint at the brush centre's Y, so the ring stays
    /// visible even when sampling fails.)
    ///
    /// `color` is RGBA in `[0, 1]`. The inner ring is drawn at half
    /// alpha so it reads as a fainter companion to the outer ring.
    ///
    /// Degenerate inputs are handled defensively:
    /// - `radius <= 0` or non-finite emits no segments (no crash).
    /// - `inner_radius >= radius` or non-finite is silently dropped.
    /// - A ring endpoint whose Y sample returns
    ///   [`HOLE_SENTINEL_HEIGHT`] (out-of-bounds, tile not loaded,
    ///   hole vertex) falls back to the brush centre's Y so a partial
    ///   stroke over a hole still shows the cursor instead of
    ///   tunnelling to `f32::MIN`.
    pub fn draw<'a, S, F>(
        &self,
        terrain: &Terrain3D,
        terrain_data: &TerrainData,
        sink: &mut S,
        color: [f32; 4],
        tile_lookup: F,
    ) where
        S: GizmoSink + ?Sized,
        F: FnMut(UVec2) -> Option<TileSampleData<'a>>,
    {
        if !self.radius.is_finite() || self.radius <= 0.0 {
            // Degenerate brush — nothing to draw. We deliberately do
            // not emit a "centre dot" here either, because the editor
            // inspector clamps `radius` to a positive minimum and a
            // zero-radius gizmo is almost always a transient state
            // during slider scrubbing.
            return;
        }

        // Bundle the per-call context (terrain handles + tile lookup)
        // so the private helpers don't each take five arguments. Clippy
        // flags the wide signatures otherwise, and rightly so — the
        // gizmo's logic is in the loop body, not the parameter list.
        let mut ctx = DrawCtx {
            terrain,
            terrain_data,
            tile_lookup,
        };

        // Sample the centre once; reuse it as the Y fallback for any
        // ring endpoint whose sample fails (e.g. lookup returns None
        // because the tile is mid-stream). This keeps the ring
        // continuous instead of dropping vertices into `f32::MIN`.
        let centre_y = ctx.sample_height_or(self.position, 0.0);

        // Outer ring at `self.radius`.
        self.draw_ring(&mut ctx, sink, color, self.radius, centre_y);

        // Optional inner falloff ring at half alpha.
        if let Some(inner) = self.inner_radius {
            if inner.is_finite() && inner > 0.0 && inner < self.radius {
                let mut faded = color;
                faded[3] *= 0.5;
                self.draw_ring(&mut ctx, sink, faded, inner, centre_y);
            }
        }

        // `+Y` orientation tick at the brush centre. Drawn last so it
        // overlaps the rings (the immediate queue paints in submission
        // order). One short upward stick is enough to disambiguate
        // "where is the cursor?" when the rings drape into a valley.
        let base = Vec3::new(self.position.x, centre_y + RING_LIFT_Y, self.position.y);
        let tip = base + Vec3::new(0.0, CENTRE_TICK_LENGTH, 0.0);
        sink.line(base, tip, color);
    }

    /// Tessellate a single ring at `ring_radius` and emit each segment
    /// to `sink`. The first vertex is at angle `0` (`+X`) and the ring
    /// is closed (segment `N-1 -> 0` is included), so the consumer gets
    /// exactly [`RING_SEGMENTS`] segments per ring.
    fn draw_ring<'a, S, F>(
        &self,
        ctx: &mut DrawCtx<'_, F>,
        sink: &mut S,
        color: [f32; 4],
        ring_radius: f32,
        centre_y: f32,
    ) where
        S: GizmoSink + ?Sized,
        F: FnMut(UVec2) -> Option<TileSampleData<'a>>,
    {
        let mut prev = self.ring_vertex(ctx, ring_radius, 0, centre_y);
        for i in 1..=RING_SEGMENTS {
            // Modulo so the final iteration emits `(N-1) -> 0`
            // and the ring closes.
            let idx = i % RING_SEGMENTS;
            let next = self.ring_vertex(ctx, ring_radius, idx, centre_y);
            sink.line(prev, next, color);
            prev = next;
        }
    }

    /// Compute the world-space position of ring vertex `i` (out of
    /// [`RING_SEGMENTS`]) at `ring_radius`. The Y component is sampled
    /// from the terrain so the vertex sits on the surface; the
    /// [`RING_LIFT_Y`] nudge avoids z-fighting.
    fn ring_vertex<'a, F>(
        &self,
        ctx: &mut DrawCtx<'_, F>,
        ring_radius: f32,
        i: u32,
        centre_y: f32,
    ) -> Vec3
    where
        F: FnMut(UVec2) -> Option<TileSampleData<'a>>,
    {
        let theta = (i as f32) * std::f32::consts::TAU / RING_SEGMENTS as f32;
        let (sin, cos) = theta.sin_cos();
        let xz = self.position + Vec2::new(cos, sin) * ring_radius;
        let y = ctx.sample_height_or(xz, centre_y);
        Vec3::new(xz.x, y + RING_LIFT_Y, xz.y)
    }
}

/// Per-`draw` call context: borrows of the terrain + the per-vertex
/// tile-lookup closure. Bundled so the private ring helpers stay
/// readable instead of taking the same five arguments each time.
struct DrawCtx<'ctx, F> {
    terrain: &'ctx Terrain3D,
    terrain_data: &'ctx TerrainData,
    tile_lookup: F,
}

impl<'a, F> DrawCtx<'_, F>
where
    F: FnMut(UVec2) -> Option<TileSampleData<'a>>,
{
    /// Sample terrain height at the given world-space XZ, falling back
    /// to `fallback_y` when the sample lands on a hole / OOB /
    /// not-yet-streamed tile (i.e. returns [`HOLE_SENTINEL_HEIGHT`]).
    fn sample_height_or(&mut self, world_xz: Vec2, fallback_y: f32) -> f32 {
        // The terrain's `world_origin_xz` offsets the grid from the
        // world origin; convert to terrain-local before sampling.
        let local_x = world_xz.x - self.terrain.world_origin_xz.x;
        let local_z = world_xz.y - self.terrain.world_origin_xz.y;
        let sample = sample_terrain_height_world_xz(
            self.terrain.grid_size,
            self.terrain.tile_world_size,
            self.terrain_data.height_range,
            (local_x, local_z),
            &mut self.tile_lookup,
        );
        if sample == HOLE_SENTINEL_HEIGHT {
            fallback_y
        } else {
            sample
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/authoring/brush_gizmo/mod.rs"]
mod tests;
