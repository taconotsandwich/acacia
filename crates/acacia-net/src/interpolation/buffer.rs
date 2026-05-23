//! Two-snapshot ring buffer keyed by `Entity`.
//!
//! For each interpolated component type we maintain one
//! `SnapshotBuffer<T>`. The buffer holds at most the two most recent
//! snapshots per entity, tagged with the server tick they arrived on.
//!
//! ## Out-of-order semantics
//!
//! Snapshots arriving with a tick strictly less than the buffer's
//! "newer" entry are stale and silently dropped. Equal-tick snapshots
//! overwrite (last-writer-wins; in practice the wire layer delivers
//! one per tick, so this only happens during local-loop tests that
//! re-push without advancing).
//!
//! ## Sampling
//!
//! `sample(entity, render_tick)` returns:
//!
//! - `None` when the entity has no snapshots.
//! - The single buffered value when only one snapshot exists.
//! - A blended value when `render_tick` falls between `older.tick`
//!   and `newer.tick`.
//! - The `newer` value clamped, when `render_tick <= older.tick`
//!   (we never sample older than the oldest buffered tick).
//! - An *extrapolated* value when `render_tick > newer.tick` and the
//!   gap is within the [`InterpolationConfig`] extrapolation cap.
//! - The frozen `newer` value when the gap exceeds the cap.
//!
//! The buffer itself doesn't know about the cap; the caller passes
//! it in as part of [`SamplingParams`]. This keeps the buffer pure
//! and lets tests exercise the math without spinning up a plugin.

use std::collections::HashMap;

use acacia_core::{Entity, Resource};

use crate::interpolation::interpolate::Interpolated;

/// One buffered snapshot: the value and the server tick it arrived on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapshotEntry<T> {
    /// Server tick this value was authored on.
    pub tick: u32,
    /// The replicated value.
    pub value: T,
}

/// Inputs to [`SnapshotBuffer::sample`]. Holds the configurable knobs
/// (delay, extrapolation cap) so the buffer math is independent of the
/// plugin's config resource.
#[derive(Debug, Clone, Copy)]
pub struct SamplingParams {
    /// Render-side tick (server tick the *renderer* wants to display).
    /// Typically `latest_server_tick - interpolation_delay`.
    pub render_tick: u32,
    /// Maximum number of ticks past the newest buffered snapshot we
    /// are willing to extrapolate. Beyond this, we freeze on the newest
    /// buffered value and snap on the next arrival.
    pub extrapolation_cap: u32,
}

/// Per-type buffer of `(entity -> two most recent snapshots)`.
///
/// Generic over the interpolated component type `T`.
pub struct SnapshotBuffer<T> {
    by_entity: HashMap<Entity, EntrySlots<T>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct EntrySlots<T> {
    /// The older of the two retained snapshots (lower tick). `None`
    /// when only one snapshot has ever been pushed.
    older: Option<SnapshotEntry<T>>,
    /// The newer of the two retained snapshots. Always set whenever
    /// the entity has any entry.
    newer: SnapshotEntry<T>,
}

impl<T: Clone> SnapshotBuffer<T> {
    /// Construct an empty buffer.
    pub fn new() -> Self {
        Self {
            by_entity: HashMap::new(),
        }
    }

    /// Push a fresh snapshot. If `tick` is older-or-equal to the
    /// existing newer entry, the buffer drops the push when older
    /// (out-of-order) and overwrites in place when equal.
    pub fn push(&mut self, entity: Entity, tick: u32, value: T) {
        match self.by_entity.get_mut(&entity) {
            None => {
                self.by_entity.insert(
                    entity,
                    EntrySlots {
                        older: None,
                        newer: SnapshotEntry { tick, value },
                    },
                );
            }
            Some(slots) => {
                if tick < slots.newer.tick {
                    // Stale: ignore.
                    return;
                }
                if tick == slots.newer.tick {
                    // Same tick: overwrite (last-writer-wins).
                    slots.newer.value = value;
                    return;
                }
                // Newer: shift newer -> older, install the new value.
                let prev_newer = std::mem::replace(&mut slots.newer, SnapshotEntry { tick, value });
                slots.older = Some(prev_newer);
            }
        }
    }

    /// Drop the entry for `entity`. Used by manual cleanup paths
    /// (despawn-driven GC).
    pub fn remove(&mut self, entity: Entity) {
        self.by_entity.remove(&entity);
    }

    /// True when no entities are buffered.
    pub fn is_empty(&self) -> bool {
        self.by_entity.is_empty()
    }

    /// Number of distinct entities currently buffered.
    pub fn len(&self) -> usize {
        self.by_entity.len()
    }

    /// Read access to the newer entry for `entity` (the most recent
    /// snapshot received). Returns `None` when the entity has never
    /// been pushed.
    pub fn newest(&self, entity: Entity) -> Option<&SnapshotEntry<T>> {
        self.by_entity.get(&entity).map(|s| &s.newer)
    }

    /// Read access to the older entry for `entity`. Returns `None`
    /// when only one snapshot has been pushed (no extrapolation
    /// velocity is available in that case).
    pub fn oldest(&self, entity: Entity) -> Option<&SnapshotEntry<T>> {
        self.by_entity.get(&entity).and_then(|s| s.older.as_ref())
    }

    /// Iterate buffered entities. Order is `HashMap`-stable per
    /// process but not deterministic across runs.
    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.by_entity.keys().copied()
    }
}

impl<T: Interpolated> SnapshotBuffer<T> {
    /// Sample the interpolated value for `entity` at `render_tick`.
    ///
    /// Returns `None` when the entity has never been pushed. With a
    /// single buffered snapshot the buffered value is returned as-is.
    /// With two, blends linearly between them; past the newer one,
    /// extrapolates up to the cap, then freezes.
    pub fn sample(&self, entity: Entity, params: SamplingParams) -> Option<T> {
        let slots = self.by_entity.get(&entity)?;
        let newer = &slots.newer;
        let render_tick = params.render_tick;

        // Single snapshot: nothing to blend.
        let Some(older) = slots.older.as_ref() else {
            return Some(newer.value.clone());
        };

        // `older.tick < newer.tick` is invariant: push enforces it.
        debug_assert!(older.tick < newer.tick);

        if render_tick <= older.tick {
            // Clamp to the oldest buffered snapshot.
            return Some(older.value.clone());
        }
        if render_tick <= newer.tick {
            // Standard interpolation window.
            let span = (newer.tick - older.tick) as f32;
            let t = ((render_tick - older.tick) as f32) / span;
            // Clamp to [0, 1] defensively (debug asserted above).
            let t = t.clamp(0.0, 1.0);
            return Some(T::interpolate(&older.value, &newer.value, t));
        }

        // render_tick > newer.tick: extrapolation territory.
        let overshoot = render_tick - newer.tick;
        if overshoot > params.extrapolation_cap {
            // Freeze on the last good sample.
            return Some(newer.value.clone());
        }
        // Project forward by `overshoot` ticks worth of the inferred
        // velocity. The velocity here is "one full (newer - older)
        // step per (newer.tick - older.tick) ticks". So `t` in the
        // extrapolate API (where `t=1` is one full step) maps as
        // overshoot / (newer.tick - older.tick).
        let span = (newer.tick - older.tick) as f32;
        let t = (overshoot as f32) / span;
        Some(T::extrapolate(&older.value, &newer.value, t))
    }
}

impl<T: Clone> Default for SnapshotBuffer<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Send + Sync + 'static> Resource for SnapshotBuffer<T> {}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Quat, Vec3};
    use std::f32::consts::PI;

    fn ent(i: u32) -> Entity {
        Entity::new(i, 1)
    }

    fn params(render_tick: u32, cap: u32) -> SamplingParams {
        SamplingParams {
            render_tick,
            extrapolation_cap: cap,
        }
    }

    #[test]
    fn push_then_newest_returns_pushed_value() {
        let mut b = SnapshotBuffer::<f32>::new();
        b.push(ent(0), 10, 3.5);
        let n = b.newest(ent(0)).unwrap();
        assert_eq!(n.tick, 10);
        assert_eq!(n.value, 3.5);
        assert!(b.oldest(ent(0)).is_none());
    }

    #[test]
    fn push_two_then_sample_midpoint_f32() {
        let mut b = SnapshotBuffer::<f32>::new();
        b.push(ent(0), 10, 0.0);
        b.push(ent(0), 20, 10.0);
        let v = b.sample(ent(0), params(15, 6)).unwrap();
        assert!((v - 5.0).abs() < 1e-5);
    }

    #[test]
    fn push_two_then_sample_midpoint_vec3() {
        let mut b = SnapshotBuffer::<Vec3>::new();
        b.push(ent(0), 10, Vec3::ZERO);
        b.push(ent(0), 20, Vec3::new(10.0, 0.0, 0.0));
        let v = b.sample(ent(0), params(15, 6)).unwrap();
        assert!((v - Vec3::new(5.0, 0.0, 0.0)).length() < 1e-5);
    }

    #[test]
    fn slerp_midpoint_quat() {
        // 180° endpoints; slerp direction is ambiguous (see the test
        // of the same shape in `interpolate.rs`). Either +PI/2 or
        // -PI/2 is a valid midpoint.
        let mut b = SnapshotBuffer::<Quat>::new();
        b.push(ent(0), 10, Quat::from_rotation_y(0.0));
        b.push(ent(0), 20, Quat::from_rotation_y(PI));
        let v = b.sample(ent(0), params(15, 6)).unwrap();
        let plus = Quat::from_rotation_y(PI / 2.0);
        let minus = Quat::from_rotation_y(-PI / 2.0);
        let d_plus = v.dot(plus).abs();
        let d_minus = v.dot(minus).abs();
        assert!(
            d_plus > 0.999 || d_minus > 0.999,
            "v={v:?}, neither +PI/2 nor -PI/2; |dot| = ({d_plus}, {d_minus})"
        );
    }

    #[test]
    fn slerp_quarter_arc_quat() {
        // Non-antipodal: short-arc midpoint is well-defined.
        let mut b = SnapshotBuffer::<Quat>::new();
        b.push(ent(0), 10, Quat::from_rotation_y(0.0));
        b.push(ent(0), 20, Quat::from_rotation_y(PI / 2.0));
        let v = b.sample(ent(0), params(15, 6)).unwrap();
        let expected = Quat::from_rotation_y(PI / 4.0);
        let dot = v.dot(expected).abs();
        assert!(dot > 0.999, "dot={dot}, v={v:?}, expected={expected:?}");
    }

    #[test]
    fn out_of_order_push_is_ignored() {
        let mut b = SnapshotBuffer::<f32>::new();
        b.push(ent(0), 20, 10.0);
        b.push(ent(0), 15, 99.0); // older than newest -> stale, ignored
        let n = b.newest(ent(0)).unwrap();
        assert_eq!(n.tick, 20);
        assert_eq!(n.value, 10.0);
        // No older entry because the second push was ignored.
        assert!(b.oldest(ent(0)).is_none());
    }

    #[test]
    fn equal_tick_push_overwrites() {
        let mut b = SnapshotBuffer::<f32>::new();
        b.push(ent(0), 20, 10.0);
        b.push(ent(0), 20, 11.0); // same tick -> overwrite
        let n = b.newest(ent(0)).unwrap();
        assert_eq!(n.value, 11.0);
    }

    #[test]
    fn three_pushes_keeps_only_last_two() {
        let mut b = SnapshotBuffer::<f32>::new();
        b.push(ent(0), 10, 0.0);
        b.push(ent(0), 20, 5.0);
        b.push(ent(0), 30, 10.0);
        let o = b.oldest(ent(0)).unwrap();
        let n = b.newest(ent(0)).unwrap();
        assert_eq!(o.tick, 20);
        assert_eq!(o.value, 5.0);
        assert_eq!(n.tick, 30);
        assert_eq!(n.value, 10.0);
    }

    #[test]
    fn sample_before_oldest_clamps_to_oldest() {
        let mut b = SnapshotBuffer::<f32>::new();
        b.push(ent(0), 10, 0.0);
        b.push(ent(0), 20, 10.0);
        let v = b.sample(ent(0), params(5, 6)).unwrap();
        assert_eq!(v, 0.0);
    }

    #[test]
    fn extrapolation_within_cap_projects() {
        let mut b = SnapshotBuffer::<f32>::new();
        b.push(ent(0), 10, 0.0);
        b.push(ent(0), 20, 10.0);
        // Render at tick 25 (5 past newer, within cap=6): t = 5/10 -> 15.
        let v = b.sample(ent(0), params(25, 6)).unwrap();
        assert!((v - 15.0).abs() < 1e-5);
    }

    #[test]
    fn extrapolation_past_cap_freezes() {
        let mut b = SnapshotBuffer::<f32>::new();
        b.push(ent(0), 10, 0.0);
        b.push(ent(0), 20, 10.0);
        // Cap = 6, overshoot = 7 -> freeze at newer value (10.0).
        let v = b.sample(ent(0), params(27, 6)).unwrap();
        assert_eq!(v, 10.0);
    }

    #[test]
    fn single_snapshot_returns_value_as_is() {
        let mut b = SnapshotBuffer::<f32>::new();
        b.push(ent(0), 10, 3.5);
        // No older entry; sample yields the single value regardless of tick.
        assert_eq!(b.sample(ent(0), params(1, 6)).unwrap(), 3.5);
        assert_eq!(b.sample(ent(0), params(99, 6)).unwrap(), 3.5);
    }

    #[test]
    fn sample_returns_none_for_unknown_entity() {
        let b = SnapshotBuffer::<f32>::new();
        assert!(b.sample(ent(0), params(1, 6)).is_none());
    }

    #[test]
    fn remove_drops_entity() {
        let mut b = SnapshotBuffer::<f32>::new();
        b.push(ent(0), 10, 0.0);
        b.remove(ent(0));
        assert!(b.is_empty());
        assert!(b.newest(ent(0)).is_none());
    }
}
