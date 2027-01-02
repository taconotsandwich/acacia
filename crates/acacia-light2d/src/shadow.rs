//! CPU-side shadow-caster collection and per-light edge culling.
//!
//! Each frame we collect `(WorldTransform2D, &ShadowCaster)` pairs, build
//! world-space polygon edges, then for each shadow-casting point or spot light
//! (sharing the [`SHADOW_LIGHT_SOFT_CAP`] budget) we AABB-cull the edges
//! against the light's bounding circle and record a `(start, count)` range into
//! a single flat edge list. The render graph's compute pass walks each light's
//! range to populate the 1D shadow map.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, glam_slice};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Active, Resource};
use glam::Vec2;

use crate::components::{PointLight2D, ShadowCaster, SpotLight2D};
use crate::frame_prep::SHADOW_LIGHT_SOFT_CAP;
use crate::shadow_pass::MAX_SHADOW_EDGES_2D;

/// Which 2D local light component occupies a shadow-map slot on an entity.
///
/// Point and spot lights share the 16-slot budget, sorted by
/// `(entity.index(), kind)` so an entity carrying both components receives
/// two independent slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShadowLightKind {
    Point,
    Spot,
}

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
/// [`crate::light_buffer::LightBuffer2D`] (which is heterogeneous and ordered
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
/// `light_entities[i]`, `light_kinds[i]`, `light_slots[i]`, and
/// `light_ranges[i]` all describe the same light at shadow-map slot `i`. The
/// slot index is also encoded into the corresponding `GpuLight2D.spot_angles[1]`
/// by `prepare_lights_2d` so the fragment shader can locate its row.
#[derive(Debug, Default)]
pub struct ShadowPreparedFrame {
    /// Flat world-space edge list across all kept lights.
    pub edges: Vec<ShadowCasterEdge>,
    /// `(edge_start, edge_count)` into `edges` for each shadow-map slot.
    /// `light_ranges.len() == light_slots.len() == light_entities.len() == light_kinds.len()`
    /// and is at most [`SHADOW_LIGHT_SOFT_CAP`].
    pub light_ranges: Vec<ShadowLightRange>,
    /// Position + radius for each shadow-map slot, for GPU consumption.
    pub light_slots: Vec<ShadowLightSlot>,
    /// Entity of the light occupying each shadow-map slot. Used by
    /// `prepare_lights_2d` to look up `slot_index` when packing `GpuLight2D`.
    pub light_entities: Vec<Entity>,
    /// Kind of the light (`Point` or `Spot`) occupying each shadow-map slot.
    pub light_kinds: Vec<ShadowLightKind>,
}

impl Resource for ShadowPreparedFrame {}

impl ShadowPreparedFrame {
    /// Look up the shadow-map slot index for a given light `(entity, kind)`,
    /// if any. Returns `-1.0` when the light is not shadow-casting (so it can
    /// be stored directly into `GpuLight2D.spot_angles[1]`).
    pub fn slot_index_for(&self, entity: Entity, kind: ShadowLightKind) -> f32 {
        self.light_entities
            .iter()
            .zip(self.light_kinds.iter())
            .position(|(&e, &k)| e == entity && k == kind)
            .map(|i| i as f32)
            .unwrap_or(-1.0)
    }

    pub fn clear(&mut self) {
        self.edges.clear();
        self.light_ranges.clear();
        self.light_slots.clear();
        self.light_entities.clear();
        self.light_kinds.clear();
    }
}

type GeneratedOccluderSource = (&'static str, Vec<(Entity, Vec<Vec2>)>);

/// Ephemeral per-frame shadow occluder polygons produced by runtime systems
/// (such as `acacia-animation2d`'s `SkeletonShadowCaster`) without mutating an
/// entity's authored [`ShadowCaster`] component.
///
/// Each producer replaces its own named source slice every frame before
/// [`prepare_shadow_frame`] runs; disabling or removing the producer component
/// drops its generated occluders on the next tick while leaving any authored
/// [`ShadowCaster`] intact so both cast shadows independently.
#[derive(Debug, Default)]
pub struct GeneratedShadowOccluders2D {
    sources: Vec<GeneratedOccluderSource>,
}

impl Resource for GeneratedShadowOccluders2D {}

impl GeneratedShadowOccluders2D {
    pub const fn new() -> Self {
        Self { sources: Vec::new() }
    }

    /// Replaces all generated `(Entity, local_polygon)` entries for `source`.
    /// Entries with fewer than 2 vertices are discarded, and the stored list is
    /// sorted by [`Entity`] for deterministic lookup.
    pub fn set_source(&mut self, source: &'static str, mut occluders: Vec<(Entity, Vec<Vec2>)>) {
        occluders.retain(|(_, shape)| shape.len() >= 2);
        occluders.sort_by_key(|(entity, _)| *entity);
        if let Some((_, existing)) = self.sources.iter_mut().find(|(name, _)| *name == source) {
            *existing = occluders;
        } else if !occluders.is_empty() {
            self.sources.push((source, occluders));
        }
    }

    /// Returns the sorted `(Entity, local_polygon)` slice currently stored for
    /// `source`, or `&[]` when absent.
    pub fn source(&self, source: &str) -> &[(Entity, Vec<Vec2>)] {
        self.sources
            .iter()
            .find(|(name, _)| *name == source)
            .map_or(&[], |(_, list)| list.as_slice())
    }

    pub fn is_empty(&self) -> bool {
        self.sources.iter().all(|(_, list)| list.is_empty())
    }

    pub fn len(&self) -> usize {
        self.sources.iter().map(|(_, list)| list.len()).sum()
    }

    pub fn clear(&mut self) {
        for (_, list) in &mut self.sources {
            list.clear();
        }
    }

    /// Invokes `f` for each generated local polygon registered for `entity`.
    pub fn for_each_entity_polygon(&self, entity: Entity, mut f: impl FnMut(&[Vec2])) {
        for (_, list) in &self.sources {
            let mut idx = list.partition_point(|(e, _)| *e < entity);
            while idx < list.len() && list[idx].0 == entity {
                f(&list[idx].1);
                idx += 1;
            }
        }
    }
}

/// Build world-space polygon edges from a local polygon under a
/// `WorldTransform2D`. Skips empty / degenerate (< 2 vertices) shapes.
///
/// Vertices form a closed polygon: edges are `[v0-v1, v1-v2, ..., v_{n-1}-v0]`.
fn collect_world_edges_from_shape(transform: &WorldTransform2D, shape: &[Vec2], out: &mut Vec<ShadowCasterEdge>) {
    let n = shape.len();
    if n < 2 {
        return;
    }
    let affine = transform.to_matrix().to_glam();
    for i in 0..n {
        let local_a = shape[i];
        let local_b = shape[(i + 1) % n];
        let world_a = affine.transform_point2(local_a);
        let world_b = affine.transform_point2(local_b);
        out.push(ShadowCasterEdge::new(world_a, world_b));
    }
}

fn collect_world_edges(transform: &WorldTransform2D, caster: &ShadowCaster, out: &mut Vec<ShadowCasterEdge>) {
    collect_world_edges_from_shape(transform, glam_slice(&caster.shape), out);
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

    edge_max_x >= light_min_x && edge_min_x <= light_max_x && edge_max_y >= light_min_y && edge_min_y <= light_max_y
}

/// `PreRender` system that populates [`ShadowPreparedFrame`].
///
/// The geometry and slot indices are shared by all camera outputs. Their
/// light uploads read these indices after selecting each output's viewport.
///
/// No-ops when [`ShadowPreparedFrame`] is absent (lazy GPU init has not yet
/// inserted it). The resource is cleared on every invocation.
pub fn prepare_shadow_frame(
    casters: Query<'_, (&'static WorldTransform2D, &'static ShadowCaster), Active>,
    transforms: Query<'_, (Entity, &'static WorldTransform2D), Active>,
    generated: Option<Res<'_, GeneratedShadowOccluders2D>>,
    point_lights: Query<'_, (Entity, &'static WorldTransform2D, &'static PointLight2D), Active>,
    spot_lights: Query<'_, (Entity, &'static WorldTransform2D, &'static SpotLight2D), Active>,
    prepared: Option<ResMut<'_, ShadowPreparedFrame>>,
) {
    let Some(mut prepared) = prepared else {
        return;
    };
    prepared.clear();

    // Step 1: world-space edges for every authored ShadowCaster and every
    // active entity carrying runtime-generated occluders.
    let mut all_edges: Vec<ShadowCasterEdge> = Vec::new();
    for (transform, caster) in casters.iter() {
        collect_world_edges(transform, caster, &mut all_edges);
    }
    if let Some(generated) = generated.as_deref()
        && !generated.is_empty()
    {
        for (entity, transform) in transforms.iter() {
            generated.for_each_entity_polygon(entity, |shape| {
                collect_world_edges_from_shape(transform, shape, &mut all_edges);
            });
        }
    }

    if all_edges.is_empty() {
        return;
    }

    // Step 2: candidate shadow-casting point and spot lights ordered
    // deterministically by `(entity.index(), kind)`. Lights with
    // `casts_shadows == false` are skipped before the soft-cap slice so they
    // never spend a shadow-map slot.
    let mut candidates: Vec<(Entity, ShadowLightKind, Vec2, f32)> = Vec::new();
    for (entity, transform, light) in point_lights.iter() {
        if !light.casts_shadows {
            continue;
        }
        candidates.push((
            entity,
            ShadowLightKind::Point,
            transform.position().to_glam(),
            light.radius,
        ));
    }
    for (entity, transform, light) in spot_lights.iter() {
        if !light.casts_shadows {
            continue;
        }
        candidates.push((
            entity,
            ShadowLightKind::Spot,
            transform.position().to_glam(),
            light.radius,
        ));
    }
    candidates.sort_by_key(|&(e, kind, _, _)| (e.index(), kind));

    // Step 3: for each candidate (in order), AABB-cull the edge list. Skip
    // lights whose AABB intersects no edge — they don't need a slot. Take
    // the first SHADOW_LIGHT_SOFT_CAP that do.
    //
    // The flat edge list is capped at `MAX_SHADOW_EDGES_2D`; once we hit the
    // cap we stop appending so that every `(start, count)` range encoded in
    // `light_ranges` stays valid against the GPU edge buffer. This prevents
    // the compute shader from reading past the storage buffer when scenes
    // get dense.
    for (entity, kind, pos, radius) in candidates {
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

        prepared.light_ranges.push(ShadowLightRange::new(start, count));
        prepared.light_slots.push(ShadowLightSlot::new(pos, radius));
        prepared.light_entities.push(entity);
        prepared.light_kinds.push(kind);
    }
}

const PREPARE_SHADOW_2D_FRAME_SET: &str = "PrepareShadow2DFrame";

/// Register [`prepare_shadow_frame`] into `PreRender` under the label
/// `"PrepareShadow2DFrame"`, ordered after `"PropagateTransforms"` so shadow
/// slots and occluder edges use the current frame's world transforms.
pub(crate) fn register_shadow_prep_system(app: &mut acacia_app::App) {
    app.schedule.add_system_to_set(
        acacia_ecs::Phase::PreRender,
        PREPARE_SHADOW_2D_FRAME_SET,
        prepare_shadow_frame,
    );
    app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "PropagateTransforms",
        PREPARE_SHADOW_2D_FRAME_SET,
    );
}

#[cfg(test)]
#[path = "tests/shadow/mod.rs"]
mod tests;
