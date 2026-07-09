//! CPU-side shadow-caster collection and per-light edge culling.
//!
//! Each frame we collect `(GlobalTransform2D, &ShadowCaster2D)` pairs, build
//! world-space polygon edges, then for each shadow-casting point light (capped
//! at [`SHADOW_LIGHT_SOFT_CAP`]) we AABB-cull the edges against the light's
//! bounding circle and record a `(start, count)` range into a single flat edge
//! list. The render graph's compute pass walks each light's range to populate
//! the 1D shadow map.
//!
//! Spec reference: the design notes
//! lines 441–456 (2D Shadow Casting), 451 (algorithm hint).
//!
//! **Future work**: `PointLight2D` does not yet expose a `casts_shadows: bool`
//! field — every point light is treated as a potential caster. When the
//! component grows that field this system should filter on it before the
//! `SHADOW_LIGHT_SOFT_CAP` slice.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::{Active, Resource};
use glam::Vec2;

use crate::components::{PointLight2D, ShadowCaster2D};
use crate::frame_prep::SHADOW_LIGHT_SOFT_CAP;
use crate::shadow_pass::MAX_SHADOW_EDGES_2D;

/// One occluder edge in world space, packed for direct GPU upload.
///
/// Layout matches the `vec4<f32>` (`sx, sy, ex, ey`) the WGSL compute shader
/// reads from the edges storage buffer.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadowCasterEdge {
    pub data: [f32; 4],
}

impl ShadowCasterEdge {
    pub fn new(start: Vec2, end: Vec2) -> Self {
        Self {
            data: [start.x, start.y, end.x, end.y],
        }
    }

    pub fn start(&self) -> Vec2 {
        Vec2::new(self.data[0], self.data[1])
    }

    pub fn end(&self) -> Vec2 {
        Vec2::new(self.data[2], self.data[3])
    }
}

/// Per-light edge range into the global [`ShadowPreparedFrame::edges`] list.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadowLightRange {
    /// Layout matches the WGSL storage buffer entry `vec4<u32>` —
    /// `[start, count, _, _]`. The trailing two slots are reserved padding.
    pub data: [u32; 4],
}

impl ShadowLightRange {
    pub fn new(start: u32, count: u32) -> Self {
        Self {
            data: [start, count, 0, 0],
        }
    }

    pub fn start(&self) -> u32 {
        self.data[0]
    }

    pub fn count(&self) -> u32 {
        self.data[1]
    }
}

/// Position + radius for one shadow-casting light, packed for GPU upload.
///
/// The compute shader uses this instead of going through the full
/// [`crate::light_buffer::Light2DBuffer`] (which is heterogeneous and ordered
/// differently). Row `i` here corresponds to shadow-map row `i`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadowLightSlot {
    /// `[pos_x, pos_y, 0, radius]`.
    pub data: [f32; 4],
}

impl ShadowLightSlot {
    pub fn new(pos: Vec2, radius: f32) -> Self {
        Self {
            data: [pos.x, pos.y, 0.0, radius],
        }
    }
}

/// Per-frame result of [`prepare_shadow_frame`]: the flat edge list for all
/// shadow-casting lights and the per-light index ranges into it.
///
/// `light_entities[i]`, `light_slots[i]`, and `light_ranges[i]` all describe
/// the same light at shadow-map slot `i`. The slot index is also encoded into
/// the corresponding `GpuLight2D.spot_angles[1]` by `prepare_lights_2d` so the
/// fragment shader can locate its row.
#[derive(Debug, Default)]
pub struct ShadowPreparedFrame {
    /// Flat world-space edge list across all kept lights.
    pub edges: Vec<ShadowCasterEdge>,
    /// `(edge_start, edge_count)` into `edges` for each shadow-map slot.
    /// `light_ranges.len() == light_slots.len() == light_entities.len()` and
    /// is at most [`SHADOW_LIGHT_SOFT_CAP`].
    pub light_ranges: Vec<ShadowLightRange>,
    /// Position + radius for each shadow-map slot, for GPU consumption.
    pub light_slots: Vec<ShadowLightSlot>,
    /// Entity of the light occupying each shadow-map slot. Used by
    /// `prepare_lights_2d` to look up `slot_index` when packing `GpuLight2D`.
    pub light_entities: Vec<Entity>,
}

impl Resource for ShadowPreparedFrame {}

impl ShadowPreparedFrame {
    /// Look up the shadow-map slot index for a given light entity, if any.
    /// Returns `-1.0` when the light is not shadow-casting (so it can be
    /// stored directly into `GpuLight2D.spot_angles[1]`).
    pub fn slot_index_for(&self, entity: Entity) -> f32 {
        self.light_entities
            .iter()
            .position(|&e| e == entity)
            .map(|i| i as f32)
            .unwrap_or(-1.0)
    }

    pub fn clear(&mut self) {
        self.edges.clear();
        self.light_ranges.clear();
        self.light_slots.clear();
        self.light_entities.clear();
    }
}

/// Build world-space polygon edges from a `ShadowCaster2D` shape under a
/// `GlobalTransform2D`. Skips empty / degenerate (< 2 vertices) shapes.
///
/// Vertices form a closed polygon: edges are `[v0-v1, v1-v2, ..., v_{n-1}-v0]`.
fn collect_world_edges(
    transform: &GlobalTransform2D,
    caster: &ShadowCaster2D,
    out: &mut Vec<ShadowCasterEdge>,
) {
    let n = caster.shape.len();
    if n < 2 {
        return;
    }
    let affine = transform.affine();
    for i in 0..n {
        let local_a = caster.shape[i];
        let local_b = caster.shape[(i + 1) % n];
        let world_a = affine.transform_point2(local_a);
        let world_b = affine.transform_point2(local_b);
        out.push(ShadowCasterEdge::new(world_a, world_b));
    }
}

/// Returns `true` when an edge could potentially shadow a circle.
///
/// Test: the edge's AABB intersects the circle's AABB. False positives are
/// fine (the GPU still has to intersect the ray); we just want to drop edges
/// that obviously can't matter for this light.
fn edge_intersects_light_aabb(edge: &ShadowCasterEdge, light_pos: Vec2, radius: f32) -> bool {
    let s = edge.start();
    let e = edge.end();
    let edge_min_x = s.x.min(e.x);
    let edge_max_x = s.x.max(e.x);
    let edge_min_y = s.y.min(e.y);
    let edge_max_y = s.y.max(e.y);

    let light_min_x = light_pos.x - radius;
    let light_max_x = light_pos.x + radius;
    let light_min_y = light_pos.y - radius;
    let light_max_y = light_pos.y + radius;

    edge_max_x >= light_min_x
        && edge_min_x <= light_max_x
        && edge_max_y >= light_min_y
        && edge_min_y <= light_max_y
}

/// `PreRender` system that populates [`ShadowPreparedFrame`].
///
/// Ordering: must run after `"PrepareLight2DViewport"` (the sprite layer
/// writes the viewport there) and before `"PrepareLights2D"` because the
/// light-prep step encodes each light's shadow-map slot index into
/// `GpuLight2D.spot_angles[1]`.
///
/// No-ops when [`ShadowPreparedFrame`] is absent (lazy GPU init has not yet
/// inserted it). The resource is cleared on every invocation.
pub fn prepare_shadow_frame(
    casters: Query<'_, (&'static GlobalTransform2D, &'static ShadowCaster2D), Active>,
    point_lights: Query<'_, (Entity, &'static GlobalTransform2D, &'static PointLight2D), Active>,
    prepared: Option<ResMut<'_, ShadowPreparedFrame>>,
) {
    let Some(mut prepared) = prepared else {
        return;
    };
    prepared.clear();

    // Step 1: world-space edges for every shadow caster in the scene.
    let mut all_edges: Vec<ShadowCasterEdge> = Vec::new();
    for (transform, caster) in casters.iter() {
        collect_world_edges(transform, caster, &mut all_edges);
    }

    if all_edges.is_empty() {
        return;
    }

    // Step 2: candidate shadow-casting point lights ordered deterministically
    // by entity index (the spec/plan calls for "deterministic order by
    // entity index"). Treat every point light as a potential caster — the
    // component has no `casts_shadows` flag yet.
    let mut candidates: Vec<(Entity, Vec2, f32)> = Vec::new();
    for (entity, transform, light) in point_lights.iter() {
        candidates.push((entity, transform.position, light.radius));
    }
    candidates.sort_by_key(|(e, _, _)| e.index());

    // Step 3: for each candidate (in order), AABB-cull the edge list. Skip
    // lights whose AABB intersects no edge — they don't need a slot. Take
    // the first SHADOW_LIGHT_SOFT_CAP that do.
    //
    // The flat edge list is capped at `MAX_SHADOW_EDGES_2D`; once we hit the
    // cap we stop appending so that every `(start, count)` range encoded in
    // `light_ranges` stays valid against the GPU edge buffer. This prevents
    // the compute shader from reading past the storage buffer when scenes
    // get dense.
    for (entity, pos, radius) in candidates {
        if prepared.light_entities.len() >= SHADOW_LIGHT_SOFT_CAP {
            break;
        }
        if prepared.edges.len() >= MAX_SHADOW_EDGES_2D {
            tracing::warn!(
                "shadow2d: edge budget {MAX_SHADOW_EDGES_2D} exhausted; \
                 dropping remaining shadow-casting lights this frame"
            );
            break;
        }

        let start = prepared.edges.len() as u32;
        let before = prepared.edges.len();
        let remaining = MAX_SHADOW_EDGES_2D - before;
        let mut taken = 0usize;
        for edge in &all_edges {
            if taken >= remaining {
                break;
            }
            if edge_intersects_light_aabb(edge, pos, radius) {
                prepared.edges.push(*edge);
                taken += 1;
            }
        }
        let count = (prepared.edges.len() - before) as u32;

        if count == 0 {
            // No relevant occluder for this light — don't burn a shadow-map slot.
            continue;
        }

        prepared
            .light_ranges
            .push(ShadowLightRange::new(start, count));
        prepared.light_slots.push(ShadowLightSlot::new(pos, radius));
        prepared.light_entities.push(entity);
    }
}

/// Register [`prepare_shadow_frame`] into `PreRender` under the label
/// `"PrepareShadow2DFrame"`, ordered between `"PrepareLight2DViewport"` and
/// `"PrepareLights2D"`.
pub(crate) fn register_shadow_prep_system(app: &mut acacia_app::App) {
    app.schedule.add_system_to_set(
        acacia_ecs::Phase::PreRender,
        "PrepareShadow2DFrame",
        prepare_shadow_frame,
    );
    // Order: viewport -> shadow prep -> light upload.
    // `"PrepareLight2DViewport"` lives in acacia-render2d; the order is a soft
    // dependency expressed as a string label so the schedule resolves it when
    // both crates are loaded.
    app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "PrepareLight2DViewport",
        "PrepareShadow2DFrame",
    );
    app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "PrepareShadow2DFrame",
        "PrepareLights2D",
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    fn caster_square(half: f32) -> ShadowCaster2D {
        ShadowCaster2D {
            shape: vec![
                Vec2::new(-half, -half),
                Vec2::new(half, -half),
                Vec2::new(half, half),
                Vec2::new(-half, half),
            ],
        }
    }

    #[test]
    fn collect_world_edges_skips_empty_shape() {
        let mut out = Vec::new();
        collect_world_edges(
            &GlobalTransform2D::identity(),
            &ShadowCaster2D { shape: Vec::new() },
            &mut out,
        );
        assert!(out.is_empty());
    }

    #[test]
    fn collect_world_edges_emits_closed_loop() {
        let mut out = Vec::new();
        collect_world_edges(
            &GlobalTransform2D::identity(),
            &caster_square(1.0),
            &mut out,
        );
        assert_eq!(out.len(), 4, "square emits 4 closed edges");
        // Final edge wraps back to vertex 0.
        let last = out.last().unwrap();
        assert_eq!(last.end(), Vec2::new(-1.0, -1.0));
    }

    #[test]
    fn collect_world_edges_applies_world_transform() {
        let mut out = Vec::new();
        let transform = GlobalTransform2D {
            position: Vec2::new(10.0, 5.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        };
        collect_world_edges(&transform, &caster_square(1.0), &mut out);
        // First vertex (-1,-1) moved to world (9,4).
        assert_eq!(out[0].start(), Vec2::new(9.0, 4.0));
    }

    #[test]
    fn edge_aabb_test_accepts_close_edge() {
        let edge = ShadowCasterEdge::new(Vec2::new(0.0, 0.0), Vec2::new(2.0, 0.0));
        assert!(edge_intersects_light_aabb(&edge, Vec2::new(1.0, 0.0), 3.0));
    }

    #[test]
    fn edge_aabb_test_rejects_far_edge() {
        let edge = ShadowCasterEdge::new(Vec2::new(50.0, 50.0), Vec2::new(60.0, 60.0));
        assert!(!edge_intersects_light_aabb(&edge, Vec2::new(0.0, 0.0), 5.0,));
    }

    #[test]
    fn shadow_prepared_frame_slot_lookup() {
        let mut frame = ShadowPreparedFrame::default();
        frame.light_entities.push(Entity::new(5, 1));
        frame.light_entities.push(Entity::new(9, 1));
        assert_eq!(frame.slot_index_for(Entity::new(5, 1)), 0.0);
        assert_eq!(frame.slot_index_for(Entity::new(9, 1)), 1.0);
        assert_eq!(frame.slot_index_for(Entity::new(99, 1)), -1.0);
    }

    #[test]
    fn shadow_light_range_packs_to_vec4_u32() {
        let r = ShadowLightRange::new(7, 3);
        assert_eq!(r.data, [7, 3, 0, 0]);
        assert_eq!(r.start(), 7);
        assert_eq!(r.count(), 3);
    }

    #[test]
    fn shadow_light_slot_packs_pos_and_radius() {
        let s = ShadowLightSlot::new(Vec2::new(1.5, -2.0), 4.0);
        assert_eq!(s.data, [1.5, -2.0, 0.0, 4.0]);
    }

    #[test]
    fn shadow_caster_edge_is_pod_16_bytes() {
        assert_eq!(std::mem::size_of::<ShadowCasterEdge>(), 16);
    }

    // -- Driven through a World so we can prove the full pipeline ----------

    use acacia_ecs::world::World;
    use acacia_ecs::{IntoSystem, System};

    fn run_prepare(world: &mut World) {
        let mut system = prepare_shadow_frame.into_system();
        system.initialize(world);
        system.run(world);
    }

    fn world_with_components() -> World {
        let mut world = World::new();
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<ShadowCaster2D>("ShadowCaster2D");
        world.register_component::<PointLight2D>("PointLight2D");
        world.insert_resource(ShadowPreparedFrame::default());
        world
    }

    #[test]
    fn prepare_no_op_without_resource() {
        let mut world = World::new();
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<ShadowCaster2D>("ShadowCaster2D");
        world.register_component::<PointLight2D>("PointLight2D");
        // ShadowPreparedFrame deliberately absent.
        run_prepare(&mut world);
        assert!(world.get_resource::<ShadowPreparedFrame>().is_none());
    }

    #[test]
    fn prepare_skips_empty_polygon() {
        let mut world = world_with_components();

        let occluder = world.spawn();
        world.add_component(occluder, GlobalTransform2D::identity());
        world.add_component(occluder, ShadowCaster2D { shape: Vec::new() });

        let light = world.spawn();
        world.add_component(
            light,
            GlobalTransform2D {
                position: Vec2::ZERO,
                ..Default::default()
            },
        );
        world.add_component(light, PointLight2D::default());

        run_prepare(&mut world);

        let frame = world.resource::<ShadowPreparedFrame>();
        assert!(frame.edges.is_empty(), "empty polygon should emit no edges");
        // No edges => no slot used.
        assert!(frame.light_entities.is_empty());
    }

    #[test]
    fn prepare_collects_world_space_edges_for_one_light() {
        let mut world = world_with_components();

        let occluder = world.spawn();
        world.add_component(
            occluder,
            GlobalTransform2D {
                position: Vec2::new(2.0, 0.0),
                ..Default::default()
            },
        );
        world.add_component(occluder, caster_square(1.0));

        let light = world.spawn();
        world.add_component(
            light,
            GlobalTransform2D {
                position: Vec2::ZERO,
                ..Default::default()
            },
        );
        world.add_component(
            light,
            PointLight2D {
                radius: 10.0,
                ..Default::default()
            },
        );

        run_prepare(&mut world);
        let frame = world.resource::<ShadowPreparedFrame>();

        assert_eq!(frame.edges.len(), 4, "square has 4 edges");
        assert_eq!(frame.light_entities.len(), 1);
        assert_eq!(frame.light_ranges.len(), 1);
        assert_eq!(frame.light_ranges[0].start(), 0);
        assert_eq!(frame.light_ranges[0].count(), 4);
        // First edge's start moved by the +2 world offset.
        assert_eq!(frame.edges[0].start(), Vec2::new(1.0, -1.0));
    }

    #[test]
    fn prepare_caps_at_16_lights() {
        let mut world = world_with_components();

        // Add one occluder near origin so every light's AABB intersects.
        let occluder = world.spawn();
        world.add_component(occluder, GlobalTransform2D::identity());
        world.add_component(occluder, caster_square(0.5));

        for _ in 0..20 {
            let light = world.spawn();
            world.add_component(
                light,
                GlobalTransform2D {
                    position: Vec2::ZERO,
                    ..Default::default()
                },
            );
            world.add_component(
                light,
                PointLight2D {
                    radius: 100.0,
                    ..Default::default()
                },
            );
        }

        run_prepare(&mut world);
        let frame = world.resource::<ShadowPreparedFrame>();

        assert_eq!(
            frame.light_entities.len(),
            SHADOW_LIGHT_SOFT_CAP,
            "exactly 16 of the 20 lights kept after the cap"
        );
        assert_eq!(frame.light_ranges.len(), SHADOW_LIGHT_SOFT_CAP);
        assert_eq!(frame.light_slots.len(), SHADOW_LIGHT_SOFT_CAP);
    }

    #[test]
    fn prepare_caps_edges_at_max_shadow_edges_2d() {
        // 1024-edge cap divided across many lights: every light's range must
        // stay valid against `prepared.edges.len()`. Construct a scene whose
        // raw edge demand exceeds the cap and assert the cap is enforced.
        let mut world = world_with_components();

        // 8 occluders of 256 edges each (using high-vertex-count polygons via
        // a stretched ring) -> ~2048 raw edges, double the cap.
        for i in 0..8 {
            let occluder = world.spawn();
            world.add_component(
                occluder,
                GlobalTransform2D {
                    position: Vec2::new(i as f32 * 0.1, 0.0),
                    ..Default::default()
                },
            );
            let mut shape = Vec::with_capacity(256);
            for k in 0..256 {
                let theta = k as f32 / 256.0 * std::f32::consts::TAU;
                shape.push(Vec2::new(theta.cos() * 0.1, theta.sin() * 0.1));
            }
            world.add_component(occluder, ShadowCaster2D { shape });
        }

        // 4 wide-radius lights so every edge passes AABB cull.
        for _ in 0..4 {
            let light = world.spawn();
            world.add_component(
                light,
                GlobalTransform2D {
                    position: Vec2::ZERO,
                    ..Default::default()
                },
            );
            world.add_component(
                light,
                PointLight2D {
                    radius: 1000.0,
                    ..Default::default()
                },
            );
        }

        run_prepare(&mut world);
        let frame = world.resource::<ShadowPreparedFrame>();

        assert!(
            frame.edges.len() <= MAX_SHADOW_EDGES_2D,
            "edge buffer must stay within MAX_SHADOW_EDGES_2D ({}); got {}",
            MAX_SHADOW_EDGES_2D,
            frame.edges.len()
        );
        // Every range must point into the (truncated) edge buffer.
        let n = frame.edges.len() as u32;
        for r in &frame.light_ranges {
            assert!(
                r.start() + r.count() <= n,
                "range [{}, {}) exceeds edges.len() = {}",
                r.start(),
                r.start() + r.count(),
                n
            );
        }
    }

    #[test]
    fn prepare_skips_lights_with_no_relevant_edges() {
        let mut world = world_with_components();

        // Occluder near origin.
        let occluder = world.spawn();
        world.add_component(occluder, GlobalTransform2D::identity());
        world.add_component(occluder, caster_square(0.5));

        // Light near origin: should get a slot.
        let near = world.spawn();
        world.add_component(
            near,
            GlobalTransform2D {
                position: Vec2::ZERO,
                ..Default::default()
            },
        );
        world.add_component(
            near,
            PointLight2D {
                radius: 5.0,
                ..Default::default()
            },
        );

        // Light far away with a small radius: AABB shouldn't intersect the
        // occluder's edges, so this light gets no slot.
        let far = world.spawn();
        world.add_component(
            far,
            GlobalTransform2D {
                position: Vec2::new(1000.0, 1000.0),
                ..Default::default()
            },
        );
        world.add_component(
            far,
            PointLight2D {
                radius: 1.0,
                ..Default::default()
            },
        );

        run_prepare(&mut world);
        let frame = world.resource::<ShadowPreparedFrame>();

        assert_eq!(frame.light_entities.len(), 1, "only the near light kept");
        assert_eq!(frame.light_entities[0], near);
    }
}
