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
//! up a render-graph fixture and lets a Tauri / C# editor route the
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
//! use acacia_terrain::{Terrain, TerrainData, TileSampleData};
//! use glam::{UVec2, Vec2};
//!
//! // Editor tool update loop:
//! fn draw_brush_preview(
//!     terrain: &Terrain,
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
use crate::components::Terrain;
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
        terrain: &Terrain,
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
    terrain: &'ctx Terrain,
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
mod tests {
    use super::*;
    use crate::data::HeightmapFormat;
    use acacia_core::AssetId;
    use acacia_loader::Handle;

    // -----------------------------------------------------------------
    // Test fixtures
    // -----------------------------------------------------------------

    /// `GizmoSink` impl that captures every emitted segment so tests
    /// can inspect tessellation count, vertex positions, and colours
    /// without spinning up a render-graph.
    #[derive(Default)]
    struct CaptureSink {
        segments: Vec<(Vec3, Vec3, [f32; 4])>,
    }

    impl GizmoSink for CaptureSink {
        fn line(&mut self, p0: Vec3, p1: Vec3, color: [f32; 4]) {
            self.segments.push((p0, p1, color));
        }
    }

    /// Build a minimal `TerrainData` with a flat height range so
    /// heightmap sampling returns a deterministic value.
    fn make_terrain_data(height: f32) -> TerrainData {
        TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (height, height),
            heightmap_resolution: 5,
            splatmap_resolution: 5,
            layers: Vec::new(),
            heightmap_format: HeightmapFormat::R16Unorm,
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: 0xFFFF_FFFF,
            collision_groups_filter: 0xFFFF_FFFF,
            tile_path_prefix: String::new(),
        }
    }

    fn make_terrain(terrain_data_handle: Handle<TerrainData>) -> Terrain {
        Terrain {
            terrain_data: terrain_data_handle,
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            world_origin_xz: Vec2::ZERO,
            streaming_config: crate::components::StreamingConfig::default(),
            clipmap_levels: 6,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
        }
    }

    /// Build a `resolution x resolution` R16Unorm heightmap where
    /// every texel encodes a value that — once mapped through
    /// `height_range = (lo, hi)` — produces a Y that varies linearly
    /// with X (so we can validate the projected ring tracks a tilted
    /// surface).
    fn ramped_heightmap_r16(resolution: u32) -> Vec<u8> {
        let count = (resolution * resolution) as usize;
        let mut out = Vec::with_capacity(count * 2);
        for y in 0..resolution {
            for x in 0..resolution {
                // Vary the encoded value with X so the bilinear sample
                // produces a +X-ascending ramp inside the tile.
                let _ = y;
                let t = x as f32 / (resolution - 1).max(1) as f32;
                let encoded = (t * u16::MAX as f32) as u16;
                out.extend_from_slice(&encoded.to_le_bytes());
            }
        }
        out
    }

    // -----------------------------------------------------------------
    // Tests
    // -----------------------------------------------------------------

    #[test]
    fn gizmo_tessellates_circle() {
        // Flat terrain at y=0 so we only validate XZ tessellation.
        let terrain_data = make_terrain_data(0.0);
        let handle = Handle::<TerrainData>::new(AssetId::new());
        let terrain = make_terrain(handle);

        let gizmo = BrushGizmo {
            position: Vec2::new(10.0, 10.0),
            radius: 5.0,
            falloff: BrushFalloff::Smooth,
            inner_radius: None,
        };

        let mut sink = CaptureSink::default();
        gizmo.draw(
            &terrain,
            &terrain_data,
            &mut sink,
            [1.0, 1.0, 1.0, 1.0],
            |_| None,
        );

        // RING_SEGMENTS outer-ring segments + 1 centre tick (no inner
        // ring because `inner_radius == None`).
        assert_eq!(sink.segments.len(), RING_SEGMENTS as usize + 1);

        // Every ring segment endpoint (i.e. not the centre tick, the
        // final one) sits ~radius from the brush centre on the XZ
        // plane. The centre tick is the LAST emitted segment per
        // `BrushGizmo::draw`.
        let ring = &sink.segments[..RING_SEGMENTS as usize];
        let centre = Vec2::new(gizmo.position.x, gizmo.position.y);
        for (i, (p0, p1, _)) in ring.iter().enumerate() {
            let d0 = (Vec2::new(p0.x, p0.z) - centre).length();
            let d1 = (Vec2::new(p1.x, p1.z) - centre).length();
            assert!(
                (d0 - gizmo.radius).abs() < 1e-3,
                "ring segment {i} start at radius {d0}, expected {}",
                gizmo.radius
            );
            assert!(
                (d1 - gizmo.radius).abs() < 1e-3,
                "ring segment {i} end at radius {d1}, expected {}",
                gizmo.radius
            );
        }

        // The centre tick: starts at centre XZ, goes straight up.
        let (base, tip, _) = sink.segments[RING_SEGMENTS as usize];
        assert!((base.x - gizmo.position.x).abs() < 1e-6);
        assert!((base.z - gizmo.position.y).abs() < 1e-6);
        assert!((tip.x - gizmo.position.x).abs() < 1e-6);
        assert!((tip.z - gizmo.position.y).abs() < 1e-6);
        assert!(tip.y > base.y, "centre tick should point in +Y");
    }

    #[test]
    fn gizmo_emits_inner_ring_when_radius_set() {
        let terrain_data = make_terrain_data(0.0);
        let handle = Handle::<TerrainData>::new(AssetId::new());
        let terrain = make_terrain(handle);

        let gizmo = BrushGizmo {
            position: Vec2::ZERO,
            radius: 10.0,
            falloff: BrushFalloff::Smooth,
            inner_radius: Some(4.0),
        };

        let mut sink = CaptureSink::default();
        gizmo.draw(
            &terrain,
            &terrain_data,
            &mut sink,
            [1.0, 1.0, 1.0, 1.0],
            |_| None,
        );

        // Outer ring (N) + inner ring (N) + centre tick (1).
        assert_eq!(sink.segments.len(), (RING_SEGMENTS as usize) * 2 + 1);

        // Inner ring segments come SECOND in submission order; check
        // they sit at the inner radius.
        let inner_start = RING_SEGMENTS as usize;
        let inner_end = inner_start + RING_SEGMENTS as usize;
        for (p0, p1, color) in &sink.segments[inner_start..inner_end] {
            let d0 = Vec2::new(p0.x, p0.z).length();
            let d1 = Vec2::new(p1.x, p1.z).length();
            assert!((d0 - 4.0).abs() < 1e-3);
            assert!((d1 - 4.0).abs() < 1e-3);
            // Inner ring drawn at half alpha to read as "fainter".
            assert!((color[3] - 0.5).abs() < 1e-6, "expected half alpha");
        }
    }

    #[test]
    fn gizmo_projects_onto_terrain() {
        // Tile with a +X ramp from y=0 to y=10. The ring centre sits
        // at (32, 32) (mid-tile), so endpoints to the east should
        // sample a higher Y than endpoints to the west.
        let resolution = 5;
        let heightmap = ramped_heightmap_r16(resolution);
        let mut terrain_data = make_terrain_data(0.0);
        terrain_data.height_range = (0.0, 10.0);
        terrain_data.heightmap_resolution = resolution;
        let handle = Handle::<TerrainData>::new(AssetId::new());
        let terrain = make_terrain(handle);

        let gizmo = BrushGizmo {
            position: Vec2::new(32.0, 32.0),
            radius: 16.0,
            falloff: BrushFalloff::Smooth,
            inner_radius: None,
        };

        let mut sink = CaptureSink::default();
        gizmo.draw(
            &terrain,
            &terrain_data,
            &mut sink,
            [1.0, 1.0, 1.0, 1.0],
            |_coord| {
                Some(TileSampleData {
                    heightmap: &heightmap,
                    format: HeightmapFormat::R16Unorm,
                    hole_mask: None,
                    resolution,
                })
            },
        );

        // Walk the ring, find the +X-most and -X-most vertices and
        // confirm the +X vertex sits visibly higher (the ramp goes up
        // with X). The exact Y depends on the bilinear sample but the
        // east endpoint must exceed the west endpoint by something
        // comparable to the ramp's slope across the ring's diameter.
        let ring = &sink.segments[..RING_SEGMENTS as usize];
        let east = ring
            .iter()
            .map(|(p, _, _)| *p)
            .max_by(|a, b| a.x.partial_cmp(&b.x).unwrap())
            .unwrap();
        let west = ring
            .iter()
            .map(|(p, _, _)| *p)
            .min_by(|a, b| a.x.partial_cmp(&b.x).unwrap())
            .unwrap();
        assert!(
            east.y > west.y + 1.0,
            "east={east:?} west={west:?}: expected the +X side to drape higher"
        );

        // Every emitted ring vertex Y must be in `[height_range.0,
        // height_range.1] + RING_LIFT_Y` — the gizmo never reads back
        // a hole sentinel on this all-solid tile.
        for (p0, p1, _) in ring {
            for p in [p0, p1] {
                assert!(
                    p.y >= 0.0 + RING_LIFT_Y - 1e-3 && p.y <= 10.0 + RING_LIFT_Y + 1e-3,
                    "ring vertex Y {y} outside lifted height range",
                    y = p.y
                );
            }
        }
    }

    #[test]
    fn gizmo_handles_zero_radius() {
        // Degenerate radius -> no draw calls and no crash. The
        // editor's slider can scrub through zero during a stroke
        // and we don't want a panic in that path.
        let terrain_data = make_terrain_data(0.0);
        let handle = Handle::<TerrainData>::new(AssetId::new());
        let terrain = make_terrain(handle);

        let gizmo = BrushGizmo {
            position: Vec2::ZERO,
            radius: 0.0,
            falloff: BrushFalloff::Smooth,
            inner_radius: None,
        };

        let mut sink = CaptureSink::default();
        gizmo.draw(
            &terrain,
            &terrain_data,
            &mut sink,
            [1.0, 1.0, 1.0, 1.0],
            |_| None,
        );

        assert!(sink.segments.is_empty(), "zero-radius gizmo emits nothing");

        // Negative and NaN radius also go through the same guard.
        for bad in [-1.0, f32::NAN, f32::INFINITY] {
            let g = BrushGizmo {
                radius: bad,
                ..gizmo.clone()
            };
            let mut s = CaptureSink::default();
            g.draw(&terrain, &terrain_data, &mut s, [1.0; 4], |_| None);
            assert!(
                s.segments.is_empty(),
                "non-positive/non-finite radius {bad} must emit no segments"
            );
        }
    }

    #[test]
    fn gizmo_falls_back_to_centre_y_on_missing_tile() {
        // `tile_lookup` returns None for every coord => every height
        // sample lands on `HOLE_SENTINEL_HEIGHT`. The gizmo must
        // substitute the brush centre's Y (also a sentinel here,
        // which we resolve to `0.0` per the same fallback) rather
        // than emit ring vertices at `f32::MIN`.
        let terrain_data = make_terrain_data(0.0);
        let handle = Handle::<TerrainData>::new(AssetId::new());
        let terrain = make_terrain(handle);

        let gizmo = BrushGizmo {
            position: Vec2::new(10.0, 10.0),
            radius: 5.0,
            falloff: BrushFalloff::Smooth,
            inner_radius: None,
        };

        let mut sink = CaptureSink::default();
        gizmo.draw(
            &terrain,
            &terrain_data,
            &mut sink,
            [1.0, 1.0, 1.0, 1.0],
            |_| None,
        );

        for (p0, p1, _) in &sink.segments {
            assert!(
                p0.y.is_finite() && p0.y > HOLE_SENTINEL_HEIGHT / 2.0,
                "p0.y={} fell through the hole-sentinel fallback",
                p0.y
            );
            assert!(
                p1.y.is_finite() && p1.y > HOLE_SENTINEL_HEIGHT / 2.0,
                "p1.y={} fell through the hole-sentinel fallback",
                p1.y
            );
        }
    }

    #[test]
    fn gizmo_drops_invalid_inner_radius() {
        let terrain_data = make_terrain_data(0.0);
        let handle = Handle::<TerrainData>::new(AssetId::new());
        let terrain = make_terrain(handle);

        // Inner radius >= outer radius is invalid; the inner ring is
        // suppressed (so we still get the outer ring + centre tick).
        let gizmo = BrushGizmo {
            position: Vec2::ZERO,
            radius: 5.0,
            falloff: BrushFalloff::Smooth,
            inner_radius: Some(5.0),
        };
        let mut sink = CaptureSink::default();
        gizmo.draw(&terrain, &terrain_data, &mut sink, [1.0; 4], |_| None);
        assert_eq!(sink.segments.len(), RING_SEGMENTS as usize + 1);

        // NaN / negative inner radius is also dropped.
        for bad in [-1.0, f32::NAN] {
            let g = BrushGizmo {
                inner_radius: Some(bad),
                ..gizmo.clone()
            };
            let mut s = CaptureSink::default();
            g.draw(&terrain, &terrain_data, &mut s, [1.0; 4], |_| None);
            assert_eq!(s.segments.len(), RING_SEGMENTS as usize + 1);
        }
    }

    #[cfg(feature = "runtime-render")]
    #[test]
    fn gizmo_emits_into_immediate_draw_queue() {
        // Sanity-check that the `GizmoSink for ImmediateDrawQueue`
        // impl is wired so production code can pass an actual queue
        // without an adapter.
        let terrain_data = make_terrain_data(0.0);
        let handle = Handle::<TerrainData>::new(AssetId::new());
        let terrain = make_terrain(handle);

        let gizmo = BrushGizmo {
            position: Vec2::ZERO,
            radius: 3.0,
            falloff: BrushFalloff::Smooth,
            inner_radius: None,
        };

        let mut queue = acacia_render::ImmediateDrawQueue::new();
        gizmo.draw(&terrain, &terrain_data, &mut queue, [1.0; 4], |_| None);

        // 64 outer-ring segments + 1 centre tick = 65 lines = 130
        // vertices.
        assert_eq!(queue.line_count(), RING_SEGMENTS as usize + 1);
        assert_eq!(queue.vertex_count(), (RING_SEGMENTS as usize + 1) * 2);
    }
}
