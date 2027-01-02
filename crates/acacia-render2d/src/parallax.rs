//! `ParallaxOffset` component, runtime `ParallaxPhase` autoscroll state, and
//! the systems that prepare differential scroll and view-filling repeat copies
//! from [`ParallaxLayer`] components.
//!
//! The parallax system is **non-mutating** against `WorldTransform2D` — it
//! writes a sidecar [`ParallaxOffset`] component (carrying the wrapped base
//! offset plus the visible copy grid) that both `SpriteGpuTable` and
//! `collect_sprites` read. Sort-derivation (`YSort` / `IsometricSort`) reads
//! the *un-offset* entity position so a parallax layer's order never drifts as
//! the camera pans or wraps.
//!
//! Children of parallax-tagged entities are not auto-offset; compose parallax
//! layers as flat entities carrying their own `SpriteRenderer`.

use acacia_core::engine::ToGlam;
use std::collections::HashSet;

use acacia_app::Time;
use acacia_core::{ComponentTypeId, Entity, Rect};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::world::World;
use acacia_ecs::{Active, Component, Resource, Without};
use acacia_loader::AssetServer;
use glam::Vec2;

use crate::camera_selection::{RenderCamera2D, active_render_camera_2d};
use crate::camera2d::pixel_perfect::output_is_capture;
use crate::camera2d::{Render2DSettings, camera_2d_target_size, render_viewport_rect_for_output};
use crate::effective_sprite::{EffectiveSpriteContributor, resolve_effective_sprite, snapshot_into};
use crate::render_feature::{compose_affine, effective_pivot, quad_bounds, resolve_atlas_asset, resolve_sprite_asset};
use crate::renderer::SpriteRenderer;
use crate::sort::ParallaxLayer;
use crate::sprite_patches::effective_sprite_size_world;

/// Maximum total repeated sprite copies emitted for a single [`ParallaxLayer`]
/// entity in one `Camera2D` view.
pub const MAX_PARALLAX_COPIES: usize = 256;

/// Visible periodic copy grid `(first[x]..first[x]+count[x]) x (first[y]..first[y]+count[y])`
/// around an entity's wrapped [`ParallaxOffset::offset`].
///
/// Stored directly inside [`ParallaxOffset`] so zooming, resizing the window,
/// or a late-loading sprite/atlas marks `ParallaxOffset` changed even when the
/// base offset bits stay identical.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ParallaxCopyRange {
    /// Repeat period per axis (`0.0` when non-repeating on that axis).
    pub period: Vec2,
    /// First integer period index per axis (`0` when `count == 1` and non-repeating).
    pub first: [i32; 2],
    /// Number of copies emitted per axis (`>= 1`, `count[0] * count[1] <= MAX_PARALLAX_COPIES`).
    pub count: [u16; 2],
}

impl Default for ParallaxCopyRange {
    fn default() -> Self {
        Self::SINGLE
    }
}

impl ParallaxCopyRange {
    /// One un-repeated instance (`count = [1, 1]`, `first = [0, 0]`).
    pub const SINGLE: Self = Self {
        period: Vec2::ZERO,
        first: [0, 0],
        count: [1, 1],
    };

    #[inline]
    pub const fn total_copies(&self) -> usize {
        (self.count[0] as usize) * (self.count[1] as usize)
    }

    #[inline]
    pub fn bits_eq(&self, other: &Self) -> bool {
        bits(self.period) == bits(other.period) && self.first == other.first && self.count == other.count
    }
}

/// World-space offset and periodic copy range applied to a parallax-tagged
/// sprite at instance-emit time. Written only when its bits or copy range
/// change.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize, Component)]
pub struct ParallaxOffset {
    pub offset: Vec2,
    #[serde(default)]
    pub copies: ParallaxCopyRange,
}

impl ParallaxOffset {
    #[inline]
    pub const fn single(offset: Vec2) -> Self {
        Self {
            offset,
            copies: ParallaxCopyRange::SINGLE,
        }
    }

    #[inline]
    pub fn bits_eq(&self, other: &Self) -> bool {
        bits(self.offset) == bits(other.offset) && self.copies.bits_eq(&other.copies)
    }

    /// Visit every copy `(copy_index, [kx, ky], copy_offset)` in deterministic
    /// `(ky, kx)` order.
    #[inline]
    pub fn for_each_copy_with_coord(&self, mut f: impl FnMut(usize, [i32; 2], Vec2)) {
        let mut copy_idx = 0usize;
        let nx = usize::from(self.copies.count[0].max(1));
        let ny = usize::from(self.copies.count[1].max(1));
        let fx = self.copies.first[0];
        let fy = self.copies.first[1];
        let px = self.copies.period.x;
        let py = self.copies.period.y;
        for iy in 0..ny {
            let ky = fy + iy as i32;
            let y = if ky == 0 || py <= 0.0 {
                self.offset.y
            } else {
                self.offset.y + (ky as f32) * py
            };
            for ix in 0..nx {
                let kx = fx + ix as i32;
                let x = if kx == 0 || px <= 0.0 {
                    self.offset.x
                } else {
                    self.offset.x + (kx as f32) * px
                };
                f(copy_idx, [kx, ky], Vec2::new(x, y));
                copy_idx += 1;
            }
        }
    }

    /// Visit every copy `(copy_index, copy_offset)` in deterministic `(ky, kx)`
    /// order.
    #[inline]
    pub fn for_each_copy_offset(&self, mut f: impl FnMut(usize, Vec2)) {
        self.for_each_copy_with_coord(|idx, _coord, offset| f(idx, offset));
    }
}

/// Runtime autoscroll phase accumulated in `f64` and wrapped strictly into
/// `[0, repeat_size)` on repeating axes.
///
/// Preserved across `World::snapshot()` and script reloads, and omitted from
/// `.node` serialization so freshly loaded scenes start at phase `0.0`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Component)]
pub(crate) struct ParallaxPhase {
    pub phase: [f64; 2],
    pub wrapped_this_frame: bool,
}

#[derive(Default)]
pub(crate) struct ParallaxOffsetScratch {
    pub(crate) targets: Vec<(Entity, ParallaxOffset)>,
    pub(crate) phases: Vec<(Entity, ParallaxPhase)>,
    pub(crate) stale: Vec<Entity>,
    pub(crate) stale_phases: Vec<Entity>,
    pub(crate) warned_cap: HashSet<Entity>,
    pub(crate) sprite_overrides: Vec<EffectiveSpriteContributor>,
}

impl Resource for ParallaxOffsetScratch {}

/// Strictly wrap `x` into `[0.0, p)` for `p > 0.0`, clamping IEEE-754 tiny
/// negative values where `x.rem_euclid(p)` equals `p` back to `0.0`.
#[inline]
pub(crate) fn wrap_period(x: f64, p: f64) -> f64 {
    let r = x.rem_euclid(p);
    if r >= p { 0.0 } else { r }
}

/// `Phase::Update` exclusive system: cleans stale parallax state, advances
/// [`ParallaxPhase`] once per tick even when no `Camera2D` exists, and updates
/// [`ParallaxOffset`] for the active `Camera2D` (or phase-only when none
/// exists).
///
/// Autoscroll never requests frames on `FrameDemand`, matching `SpriteAnimator`.
pub fn parallax_offset_system(world: &mut World) {
    remove_stale_parallax_state(world);
    advance_parallax_phases(world);
    if let Some(camera) = active_render_camera_2d(world) {
        prepare_parallax_for_camera_2d_inner(world, &camera, false);
    } else {
        prepare_parallax_without_camera_2d(world);
    }
}

pub(crate) fn remove_stale_parallax_state(world: &mut World) {
    let (mut stale, mut stale_phases) = world.get_resource_mut::<ParallaxOffsetScratch>().map_or_else(
        || (Vec::new(), Vec::new()),
        |mut scratch| {
            let s = &mut *scratch;
            (std::mem::take(&mut s.stale), std::mem::take(&mut s.stale_phases))
        },
    );
    stale.clear();
    stale_phases.clear();
    world.query_each::<(Entity, &ParallaxOffset), Active, Without<ParallaxLayer>>(|(entity, _)| {
        stale.push(entity);
    });
    if is_registered::<ParallaxPhase>(world) {
        world.query_each::<(Entity, &ParallaxPhase), Active, Without<ParallaxLayer>>(|(entity, _)| {
            stale_phases.push(entity);
        });
    }
    if !stale.is_empty()
        && let Some(mut scratch) = world.get_resource_mut::<ParallaxOffsetScratch>()
    {
        for &entity in &stale {
            scratch.warned_cap.remove(&entity);
        }
    }
    for entity in stale.drain(..) {
        world.remove_component::<ParallaxOffset>(entity);
    }
    for entity in stale_phases.drain(..) {
        world.remove_component::<ParallaxPhase>(entity);
    }
    if let Some(mut scratch) = world.get_resource_mut::<ParallaxOffsetScratch>() {
        let s = &mut *scratch;
        s.stale = stale;
        s.stale_phases = stale_phases;
    }
}

fn advance_parallax_phases(world: &mut World) {
    let mut phases = world
        .get_resource_mut::<ParallaxOffsetScratch>()
        .map_or_else(Vec::new, |mut scratch| std::mem::take(&mut scratch.phases));
    phases.clear();

    let phase_registered = is_registered::<ParallaxPhase>(world);
    let mut needs_registration = false;
    {
        let time = world.get_resource::<Time>();
        let mut step_layer = |entity: Entity, layer: &ParallaxLayer, current: Option<&ParallaxPhase>| {
            let dt = if layer.autoscroll.to_glam() == Vec2::ZERO {
                0.0
            } else {
                time.as_ref()
                    .and_then(|t| t.clock(layer.clock))
                    .map_or(0.0, |c| c.delta_time)
            };
            if !dt.is_finite() || dt == 0.0 {
                if let Some(cur) = current
                    && cur.wrapped_this_frame
                {
                    phases.push((
                        entity,
                        ParallaxPhase {
                            phase: cur.phase,
                            wrapped_this_frame: false,
                        },
                    ));
                }
                return;
            }
            let prev = current.copied().unwrap_or_default();
            let mut next = ParallaxPhase {
                phase: prev.phase,
                wrapped_this_frame: false,
            };
            let (autoscroll, repeat_size) = (layer.autoscroll.to_array(), layer.repeat_size.to_array());
            for a in 0..2 {
                let vel = f64::from(autoscroll[a]);
                let p = f64::from(repeat_size[a]);
                if vel != 0.0 {
                    let raw = prev.phase[a] + vel * f64::from(dt);
                    if p > 0.0 {
                        if raw < 0.0 || raw >= p {
                            next.wrapped_this_frame = true;
                        }
                        next.phase[a] = wrap_period(raw, p);
                    } else {
                        next.phase[a] = raw;
                    }
                } else if p > 0.0 && (prev.phase[a] < 0.0 || prev.phase[a] >= p) {
                    next.wrapped_this_frame = true;
                    next.phase[a] = wrap_period(prev.phase[a], p);
                }
            }
            let changed = current.is_none_or(|cur| {
                cur.phase[0].to_bits() != next.phase[0].to_bits()
                    || cur.phase[1].to_bits() != next.phase[1].to_bits()
                    || cur.wrapped_this_frame != next.wrapped_this_frame
            });
            if changed {
                if !phase_registered {
                    needs_registration = true;
                }
                phases.push((entity, next));
            }
        };

        if phase_registered {
            world.query_each::<(Entity, &ParallaxLayer, Option<&ParallaxPhase>), Active, ()>(
                |(entity, layer, current)| step_layer(entity, layer, current),
            );
        } else {
            world.query_each::<(Entity, &ParallaxLayer), Active, ()>(|(entity, layer)| step_layer(entity, layer, None));
        }
    }

    if needs_registration {
        world.register_component::<ParallaxPhase>("ParallaxPhase");
    }
    for (entity, phase) in phases.drain(..) {
        world.add_component(entity, phase);
    }
    if let Some(mut scratch) = world.get_resource_mut::<ParallaxOffsetScratch>() {
        scratch.phases = phases;
    }
}

fn prepare_parallax_without_camera_2d(world: &mut World) {
    let mut targets = world
        .get_resource_mut::<ParallaxOffsetScratch>()
        .map_or_else(Vec::new, |mut scratch| std::mem::take(&mut scratch.targets));
    targets.clear();
    let phase_registered = is_registered::<ParallaxPhase>(world);

    let mut visit =
        |entity: Entity, layer: &ParallaxLayer, phase: Option<&ParallaxPhase>, current: Option<&ParallaxOffset>| {
            if current.is_none() && phase.is_none() && layer.autoscroll.to_glam() == Vec2::ZERO {
                return;
            }
            let phase_vec = phase.map_or(Vec2::ZERO, |p| Vec2::new(p.phase[0] as f32, p.phase[1] as f32));
            let desired = ParallaxOffset::single(phase_vec);
            if current.is_none_or(|cur| !cur.bits_eq(&desired)) {
                targets.push((entity, desired));
            }
        };

    if phase_registered {
        world.query_each::<(Entity, &ParallaxLayer, Option<&ParallaxPhase>, Option<&ParallaxOffset>), Active, ()>(
            |(entity, layer, phase, current)| visit(entity, layer, phase, current),
        );
    } else {
        world.query_each::<(Entity, &ParallaxLayer, Option<&ParallaxOffset>), Active, ()>(
            |(entity, layer, current)| visit(entity, layer, None, current),
        );
    }

    for (entity, offset) in targets.drain(..) {
        world.add_component(entity, offset);
    }
    if let Some(mut scratch) = world.get_resource_mut::<ParallaxOffsetScratch>() {
        scratch.targets = targets;
    }
}

/// Prepare [`ParallaxOffset`] for a `World3D` view: no camera-position tracking
/// and no camera-relative wrapping (a single copy at `entity_pos + phase`).
pub(crate) fn prepare_parallax_for_world_3d(world: &mut World) {
    remove_stale_parallax_state(world);
    let mut targets = world
        .get_resource_mut::<ParallaxOffsetScratch>()
        .map_or_else(Vec::new, |mut scratch| std::mem::take(&mut scratch.targets));
    targets.clear();
    let phase_registered = is_registered::<ParallaxPhase>(world);

    let mut visit = |entity: Entity, phase: Option<&ParallaxPhase>, current: Option<&ParallaxOffset>| {
        let phase_vec = phase.map_or(Vec2::ZERO, |p| Vec2::new(p.phase[0] as f32, p.phase[1] as f32));
        let desired = ParallaxOffset::single(phase_vec);
        if current.is_none_or(|cur| !cur.bits_eq(&desired)) {
            targets.push((entity, desired));
        }
    };

    if phase_registered {
        world.query_each::<(Entity, &ParallaxLayer, Option<&ParallaxPhase>, Option<&ParallaxOffset>), Active, ()>(
            |(entity, _layer, phase, current)| visit(entity, phase, current),
        );
    } else {
        world.query_each::<(Entity, &ParallaxLayer, Option<&ParallaxOffset>), Active, ()>(
            |(entity, _layer, current)| visit(entity, None, current),
        );
    }

    for (entity, offset) in targets.drain(..) {
        world.add_component(entity, offset);
    }
    if let Some(mut scratch) = world.get_resource_mut::<ParallaxOffsetScratch>() {
        scratch.targets = targets;
    }
}

/// Prepare [`ParallaxOffset`] (wrapped base offset and visible copy range) for
/// `camera` without advancing [`ParallaxPhase`].
pub(crate) fn prepare_parallax_for_camera_2d(world: &mut World, camera: &RenderCamera2D) {
    prepare_parallax_for_camera_2d_inner(world, camera, true);
}

fn prepare_parallax_for_camera_2d_inner(world: &mut World, camera: &RenderCamera2D, clean_stale: bool) {
    if clean_stale {
        remove_stale_parallax_state(world);
    }
    let screen = camera_2d_target_size(world, &camera.camera);
    let settings = Render2DSettings::from_world(world);
    let cam_center = camera.transform.position();
    let capture = output_is_capture(world);
    let viewport = render_viewport_rect_for_output(&camera.camera, cam_center.to_glam(), &screen, &settings, capture);
    prepare_parallax_at_viewport(world, cam_center.to_glam(), viewport);
}

pub(crate) fn prepare_parallax_at_viewport(world: &mut World, cam_center: Vec2, viewport: Rect) {
    let (mut targets, mut warned_cap, mut sprite_overrides) =
        world.get_resource_mut::<ParallaxOffsetScratch>().map_or_else(
            || (Vec::new(), HashSet::new(), Vec::new()),
            |mut scratch| {
                let s = &mut *scratch;
                (
                    std::mem::take(&mut s.targets),
                    std::mem::take(&mut s.warned_cap),
                    std::mem::take(&mut s.sprite_overrides),
                )
            },
        );
    targets.clear();
    snapshot_into(world, &mut sprite_overrides);

    let phase_registered = is_registered::<ParallaxPhase>(world);
    let renderer_registered = is_registered::<SpriteRenderer>(world);
    let transform_registered = is_registered::<WorldTransform2D>(world);
    let asset_server = world.get_resource::<AssetServer>();
    let v_min = viewport.min();
    let v_max = viewport.max();

    let mut visit =
        |entity: Entity, layer: &ParallaxLayer, phase: Option<&ParallaxPhase>, current: Option<&ParallaxOffset>| {
            let phase_vals = phase.map_or([0.0, 0.0], |p| p.phase);
            let desired = if layer.repeat_size.to_glam() == Vec2::ZERO {
                let offset = Vec2::new(
                    compute_axis_base_offset(cam_center.x, layer.scroll_factor.x, phase_vals[0], 0.0, 0.0),
                    compute_axis_base_offset(cam_center.y, layer.scroll_factor.y, phase_vals[1], 0.0, 0.0),
                );
                ParallaxOffset::single(offset)
            } else {
                compute_repeating_parallax_offset(
                    world,
                    entity,
                    layer,
                    phase_vals,
                    cam_center,
                    v_min.to_glam(),
                    v_max.to_glam(),
                    renderer_registered,
                    transform_registered,
                    &sprite_overrides,
                    asset_server.as_deref(),
                    &mut warned_cap,
                )
            };
            if current.is_none_or(|cur| !cur.bits_eq(&desired)) {
                targets.push((entity, desired));
            }
        };

    if phase_registered {
        world.query_each::<(Entity, &ParallaxLayer, Option<&ParallaxPhase>, Option<&ParallaxOffset>), Active, ()>(
            |(entity, layer, phase, current)| visit(entity, layer, phase, current),
        );
    } else {
        world.query_each::<(Entity, &ParallaxLayer, Option<&ParallaxOffset>), Active, ()>(
            |(entity, layer, current)| visit(entity, layer, None, current),
        );
    }
    drop(asset_server);

    for (entity, offset) in targets.drain(..) {
        world.add_component(entity, offset);
    }
    if let Some(mut scratch) = world.get_resource_mut::<ParallaxOffsetScratch>() {
        let s = &mut *scratch;
        s.targets = targets;
        s.warned_cap = warned_cap;
        s.sprite_overrides = sprite_overrides;
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_repeating_parallax_offset(
    world: &World,
    entity: Entity,
    layer: &ParallaxLayer,
    phase: [f64; 2],
    cam_center: Vec2,
    v_min: Vec2,
    v_max: Vec2,
    renderer_registered: bool,
    transform_registered: bool,
    sprite_overrides: &[EffectiveSpriteContributor],
    asset_server: Option<&AssetServer>,
    warned_cap: &mut HashSet<Entity>,
) -> ParallaxOffset {
    let mut tx_pos = Vec2::ZERO;
    let mut local_min = Vec2::ZERO;
    let mut local_max = Vec2::ZERO;
    let mut sprite_ready = false;

    if renderer_registered
        && transform_registered
        && let Some(row) = world.query_one::<(&WorldTransform2D, &SpriteRenderer), Active, ()>(entity)
    {
        let (transform, renderer) = row.get();
        tx_pos = transform.position().to_glam();
        let sprite_handle =
            resolve_effective_sprite(sprite_overrides, world, entity).unwrap_or_else(|| renderer.sprite.clone());
        if let Some(sprite) = resolve_sprite_asset(&sprite_handle, asset_server)
            && resolve_atlas_asset(&sprite.atlas, asset_server).is_some()
        {
            let local_bounds = quad_bounds(
                compose_affine(
                    Vec2::ZERO,
                    transform.rotation(),
                    transform.scale().to_glam(),
                    effective_sprite_size_world(renderer, &sprite),
                ),
                effective_pivot(renderer, &sprite),
            );
            local_min = local_bounds.min().to_glam();
            local_max = local_bounds.max().to_glam();
            sprite_ready = true;
        }
    } else if transform_registered && let Some(row) = world.query_one::<&WorldTransform2D, Active, ()>(entity) {
        tx_pos = row.get().position().to_glam();
    }

    let mut m = [0.0_f64; 2];
    for a in 0..2 {
        let p_f32 = layer.repeat_size.to_array()[a];
        if p_f32 > 0.0 {
            let p = f64::from(p_f32);
            let factor = 1.0_f32 - layer.scroll_factor.to_array()[a];
            let unwrapped_off = f64::from(cam_center[a]) * f64::from(factor) + phase[a];
            let anchor = f64::from(tx_pos[a]) + unwrapped_off;
            let b_min = anchor + f64::from(local_min[a]);
            let b_max = anchor + f64::from(local_max[a]);
            let b_center = 0.5 * (b_min + b_max);
            let v_center_a = 0.5 * (f64::from(v_min[a]) + f64::from(v_max[a]));
            let m_raw = ((b_center - v_center_a) / p + 0.5).floor();
            m[a] = if m_raw.is_finite() { m_raw } else { 0.0 };
        }
    }

    let base_offset = Vec2::new(
        compute_axis_base_offset(
            cam_center.x,
            layer.scroll_factor.x,
            phase[0],
            m[0],
            f64::from(layer.repeat_size.x),
        ),
        compute_axis_base_offset(
            cam_center.y,
            layer.scroll_factor.y,
            phase[1],
            m[1],
            f64::from(layer.repeat_size.y),
        ),
    );

    if !sprite_ready {
        return ParallaxOffset::single(base_offset);
    }

    let mut raw_first = [0.0_f64; 2];
    let mut raw_count = [1.0_f64; 2];
    for a in 0..2 {
        let p_f32 = layer.repeat_size.to_array()[a];
        let v_min_a = f64::from(v_min[a]);
        let v_max_a = f64::from(v_max[a]);
        if p_f32 > 0.0 && v_max_a > v_min_a {
            let p = f64::from(p_f32);
            let base_pos = f64::from(tx_pos[a] + base_offset[a]);
            let s_min = base_pos + f64::from(local_min[a]);
            let s_max = base_pos + f64::from(local_max[a]);
            let k_first_f = ((v_min_a - s_max) / p).floor() + 1.0;
            let k_last_f = ((v_max_a - s_min) / p).ceil() - 1.0;
            if !k_first_f.is_finite() || !k_last_f.is_finite() {
                raw_first[a] = 0.0;
                raw_count[a] = f64::INFINITY;
            } else if k_last_f >= k_first_f {
                raw_first[a] = k_first_f;
                raw_count[a] = k_last_f - k_first_f + 1.0;
            }
        }
    }

    let total_raw = raw_count[0] * raw_count[1];
    let exceeded = total_raw.is_nan() || total_raw > MAX_PARALLAX_COPIES as f64;
    if exceeded && warned_cap.insert(entity) {
        tracing::warn!(
            target: "acacia_render2d",
            ?entity,
            repeat_size = ?layer.repeat_size,
            max_copies = MAX_PARALLAX_COPIES,
            "ParallaxLayer repeat_size requires more copies than the per-entity cap; drawing nearest copies"
        );
    }

    let (nx, ny) = clamp_copy_counts_2d(raw_count[0], raw_count[1], MAX_PARALLAX_COPIES);
    let max_idx = MAX_PARALLAX_COPIES as f64;
    let fx = if (nx as f64) < raw_count[0] {
        -((nx as i32) / 2)
    } else {
        raw_first[0].clamp(-max_idx, max_idx) as i32
    };
    let fy = if (ny as f64) < raw_count[1] {
        -((ny as i32) / 2)
    } else {
        raw_first[1].clamp(-max_idx, max_idx) as i32
    };

    ParallaxOffset {
        offset: base_offset,
        copies: ParallaxCopyRange {
            period: layer.repeat_size.to_glam(),
            first: [fx, fy],
            count: [nx, ny],
        },
    }
}

#[inline]
fn compute_axis_base_offset(cam_c: f32, scroll_s: f32, phase: f64, m: f64, period: f64) -> f32 {
    let factor = 1.0_f32 - scroll_s;
    if phase == 0.0 && m == 0.0 {
        cam_c * factor
    } else {
        let base = f64::from(cam_c) * f64::from(factor) + phase;
        let shifted = if m == 0.0 { base } else { base - m * period };
        shifted as f32
    }
}

fn clamp_copy_counts_2d(rx: f64, ry: f64, budget: usize) -> (u16, u16) {
    let budget_f = budget as f64;
    let rx_c = if rx.is_nan() { 1.0 } else { rx.clamp(1.0, budget_f) };
    let ry_c = if ry.is_nan() { 1.0 } else { ry.clamp(1.0, budget_f) };
    if rx_c * ry_c <= budget_f {
        return (rx_c as u16, ry_c as u16);
    }
    let side_floor = (budget_f.sqrt().floor() as usize).max(1);
    if (ry_c as usize) <= side_floor {
        let ny = (ry_c as usize).max(1);
        let nx = (budget / ny).max(1);
        (nx as u16, ny as u16)
    } else if (rx_c as usize) <= side_floor {
        let nx = (rx_c as usize).max(1);
        let ny = (budget / nx).max(1);
        (nx as u16, ny as u16)
    } else {
        let scale = (budget_f / (rx_c * ry_c)).sqrt();
        let nx = ((rx_c * scale).floor() as usize).clamp(1, budget);
        let ny = (budget / nx).clamp(1, ry_c as usize);
        (nx as u16, ny as u16)
    }
}

fn is_registered<T: 'static>(world: &World) -> bool {
    world.component_registry().get(ComponentTypeId::of::<T>()).is_some()
}

fn bits(offset: Vec2) -> [u32; 2] {
    offset.to_array().map(f32::to_bits)
}

#[cfg(test)]
#[path = "tests/parallax/mod.rs"]
mod tests;
