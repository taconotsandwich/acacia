#[cfg(feature = "dimension-2d")]
use acacia_core::Vector2;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::ToScript;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use std::sync::Arc;

use acacia_core::{AssetRef, Entity};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_curve::Curve;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::Vec3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::ZoneErrorCode;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::ZoneHit;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::registry::Inventory;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::resolve::{
    CompiledProfile, RawZoneHit, ResolveSource, WarnedConflicts, collect_contributions, resolve_contributions,
};
#[cfg(feature = "dimension-2d")]
use crate::{ZoneBounds2D, ZoneGeometry2D};
#[cfg(feature = "dimension-3d")]
use crate::{ZoneBounds3D, ZoneGeometry3D};
use crate::{ZoneError, ZoneLayerMask, ZoneProfile, ZoneType};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Clone)]
pub(crate) struct GlobalZoneRow {
    pub entity: Entity,
    pub priority: i32,
    pub layers: u32,
    pub weight: f32,
    pub profile_slot: usize,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Clone)]
pub(crate) struct BoundedZoneRow<G, B> {
    pub entity: Entity,
    pub priority: i32,
    pub layers: u32,
    pub weight: f32,
    pub blend_distance: f32,
    pub falloff: Option<Arc<Curve<f32>>>,
    pub expanded_bounds: B,
    pub geometry: Arc<G>,
    pub profile_slot: usize,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) struct SnapshotData<G, B> {
    pub revision: u64,
    pub registry: Option<Arc<std::sync::RwLock<crate::registry::RegistryState>>>,
    pub inventory: Arc<Inventory>,
    pub profiles: Vec<CompiledProfile>,
    pub globals: Vec<GlobalZoneRow>,
    pub bounded: Vec<BoundedZoneRow<G, B>>,
    pub warned: WarnedConflicts,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl<G, B> SnapshotData<G, B> {
    pub(crate) fn empty() -> Arc<Self> {
        Arc::new(Self {
            revision: 0,
            registry: None,
            inventory: Arc::default(),
            profiles: Vec::new(),
            globals: Vec::new(),
            bounded: Vec::new(),
            warned: WarnedConflicts::default(),
        })
    }

    fn resolve_source(&self) -> ResolveSource<'_> {
        ResolveSource {
            registry: self.registry.as_ref(),
            inventory: &self.inventory,
            profiles: &self.profiles,
            warned: &self.warned,
        }
    }

    pub(crate) fn zone_count(&self) -> usize {
        self.globals.len() + self.bounded.len()
    }
}

/// Reusable caller-owned scratch storage for preallocated zone queries.
#[derive(Debug, Default)]
pub struct ZoneQueryBuffer {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    hits: Vec<RawZoneHit>,
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    min_capacity: usize,
}

impl ZoneQueryBuffer {
    /// Allocates query scratch space for at least `capacity` raw zone hits,
    /// failing as [`Self::reserve`] fails.
    pub fn new(capacity: usize) -> Result<Self, ZoneError> {
        let mut buffer = Self::default();
        buffer.reserve(capacity)?;
        Ok(buffer)
    }

    /// Returns the number of zone hits the buffer can hold without reallocating.
    pub fn capacity(&self) -> usize {
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            self.hits.capacity()
        }
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        {
            self.min_capacity
        }
    }

    /// Ensures the buffer can hold at least `capacity` raw zone hits.
    ///
    /// Scripts choose the capacity, so the space is reserved fallibly: an
    /// allocator that refuses fails with [`crate::ZoneErrorCode::InvalidValue`] and
    /// leaves the buffer as it was, instead of aborting.
    pub fn reserve(&mut self, capacity: usize) -> Result<(), ZoneError> {
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            let len = self.hits.len();
            if capacity > self.hits.capacity() {
                self.hits.try_reserve_exact(capacity - len).map_err(|_| {
                    ZoneError::new(
                        ZoneErrorCode::InvalidValue,
                        format!("a query buffer for {capacity} zone hits needs more memory than could be allocated"),
                    )
                })?;
            }
        }
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        {
            self.min_capacity = self.min_capacity.max(capacity);
        }
        Ok(())
    }

    /// Borrows this buffer's already-evaluated 2D hits without rescanning.
    #[cfg(feature = "dimension-2d")]
    #[doc(hidden)]
    pub fn view_2d<'a>(&'a mut self, snapshot: &ZoneSnapshot2D, point: Vec2, layers: ZoneLayerMask) -> ZoneQuery2D<'a> {
        ZoneQuery2D {
            snapshot: snapshot.data.clone(),
            point,
            layers,
            hits: HitStorage::Borrowed(&mut self.hits),
        }
    }

    /// Borrows this buffer's already-evaluated 3D hits without rescanning.
    #[cfg(feature = "dimension-3d")]
    #[doc(hidden)]
    pub fn view_3d<'a>(&'a mut self, snapshot: &ZoneSnapshot3D, point: Vec3, layers: ZoneLayerMask) -> ZoneQuery3D<'a> {
        ZoneQuery3D {
            snapshot: snapshot.data.clone(),
            point,
            layers,
            hits: HitStorage::Borrowed(&mut self.hits),
        }
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Debug)]
enum HitStorage<'a> {
    Owned(Vec<RawZoneHit>),
    Borrowed(&'a mut Vec<RawZoneHit>),
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl HitStorage<'_> {
    fn as_slice(&self) -> &[RawZoneHit] {
        match self {
            Self::Owned(hits) => hits,
            Self::Borrowed(hits) => hits,
        }
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl Clone for HitStorage<'static> {
    fn clone(&self) -> Self {
        match self {
            Self::Owned(hits) => Self::Owned(hits.clone()),
            Self::Borrowed(hits) => Self::Owned(hits.to_vec()),
        }
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl PartialEq for HitStorage<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

/// Discriminant identifying whether a shared [`ZoneQuery`] came from 2D or 3D.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZoneDimension {
    TwoD,
    ThreeD,
}

/// One zone's contribution to an evaluated override type.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ZoneContribution<T> {
    pub entity: Entity,
    pub profile: AssetRef<ZoneProfile>,
    pub priority: i32,
    pub is_global: bool,
    pub factor: f32,
    pub resolved_weight: f64,
    pub value: T,
}

/// The factor a zone applies with at `distance` outside its shape: its full
/// weight inside, then across the blend band the share `curve` gives at the
/// distance's fraction of the band, or a linear fade without one, and nothing
/// past the band.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) fn falloff(weight: f32, blend_distance: f32, curve: Option<&Curve<f32>>, distance: f32) -> f32 {
    let f = if distance <= 0.0 {
        1.0
    } else if blend_distance > 0.0 && distance <= blend_distance {
        let t = distance / blend_distance;
        match curve {
            Some(curve) => curve.sample(t).clamp(0.0, 1.0),
            None => 1.0 - t,
        }
    } else {
        0.0
    };
    let factor = weight * f;
    if factor > 0.0 { factor } else { 0.0 }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn push_hit_checked(hits: &mut Vec<RawZoneHit>, bounded_capacity: bool, hit: RawZoneHit) -> Result<(), ZoneError> {
    if bounded_capacity && hits.len() == hits.capacity() {
        hits.clear();
        return Err(ZoneError::new(
            ZoneErrorCode::InsufficientCapacity,
            "query buffer capacity exceeded",
        ));
    }
    hits.push(hit);
    Ok(())
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn sort_hits(hits: &mut [RawZoneHit]) {
    hits.sort_unstable_by_key(|hit| (hit.priority, !hit.is_global, hit.entity));
}

#[cfg(feature = "dimension-2d")]
fn evaluate_snapshot_2d(
    snap: &SnapshotData<ZoneGeometry2D, ZoneBounds2D>,
    point: Vec2,
    layers: ZoneLayerMask,
    hits: &mut Vec<RawZoneHit>,
    bounded_capacity: bool,
) -> Result<(), ZoneError> {
    if !point.is_finite() {
        return Err(ZoneError::new(
            ZoneErrorCode::InvalidValue,
            "2D query point must be finite",
        ));
    }
    hits.clear();
    let mask = layers.value();
    if mask == 0 {
        return Ok(());
    }
    for row in &snap.globals {
        if row.layers & mask == 0 {
            continue;
        }
        let factor = falloff(row.weight, 0.0, None, 0.0);
        if factor == 0.0 {
            continue;
        }
        push_hit_checked(
            hits,
            bounded_capacity,
            RawZoneHit {
                entity: row.entity,
                profile_id: snap.profiles[row.profile_slot].profile_id,
                profile_slot: row.profile_slot,
                priority: row.priority,
                is_global: true,
                factor,
            },
        )?;
    }
    for row in &snap.bounded {
        if row.layers & mask == 0 {
            continue;
        }
        if point.x < row.expanded_bounds.min.x
            || point.x > row.expanded_bounds.max.x
            || point.y < row.expanded_bounds.min.y
            || point.y > row.expanded_bounds.max.y
        {
            continue;
        }
        let d = row.geometry.project(point).distance;
        let factor = falloff(row.weight, row.blend_distance, row.falloff.as_deref(), d);
        if factor == 0.0 {
            continue;
        }
        push_hit_checked(
            hits,
            bounded_capacity,
            RawZoneHit {
                entity: row.entity,
                profile_id: snap.profiles[row.profile_slot].profile_id,
                profile_slot: row.profile_slot,
                priority: row.priority,
                is_global: false,
                factor,
            },
        )?;
    }
    sort_hits(hits);
    Ok(())
}

#[cfg(feature = "dimension-3d")]
fn evaluate_snapshot_3d(
    snap: &SnapshotData<ZoneGeometry3D, ZoneBounds3D>,
    point: Vec3,
    layers: ZoneLayerMask,
    hits: &mut Vec<RawZoneHit>,
    bounded_capacity: bool,
) -> Result<(), ZoneError> {
    if !point.is_finite() {
        return Err(ZoneError::new(
            ZoneErrorCode::InvalidValue,
            "3D query point must be finite",
        ));
    }
    hits.clear();
    let mask = layers.value();
    if mask == 0 {
        return Ok(());
    }
    for row in &snap.globals {
        if row.layers & mask == 0 {
            continue;
        }
        let factor = falloff(row.weight, 0.0, None, 0.0);
        if factor == 0.0 {
            continue;
        }
        push_hit_checked(
            hits,
            bounded_capacity,
            RawZoneHit {
                entity: row.entity,
                profile_id: snap.profiles[row.profile_slot].profile_id,
                profile_slot: row.profile_slot,
                priority: row.priority,
                is_global: true,
                factor,
            },
        )?;
    }
    for row in &snap.bounded {
        if row.layers & mask == 0 {
            continue;
        }
        if point.x < row.expanded_bounds.min.x
            || point.x > row.expanded_bounds.max.x
            || point.y < row.expanded_bounds.min.y
            || point.y > row.expanded_bounds.max.y
            || point.z < row.expanded_bounds.min.z
            || point.z > row.expanded_bounds.max.z
        {
            continue;
        }
        let d = row.geometry.project(point).distance;
        let factor = falloff(row.weight, row.blend_distance, row.falloff.as_deref(), d);
        if factor == 0.0 {
            continue;
        }
        push_hit_checked(
            hits,
            bounded_capacity,
            RawZoneHit {
                entity: row.entity,
                profile_id: snap.profiles[row.profile_slot].profile_id,
                profile_slot: row.profile_slot,
                priority: row.priority,
                is_global: false,
                factor,
            },
        )?;
    }
    sort_hits(hits);
    Ok(())
}

/// Immutable snapshot of all prepared 2D zones at a monotonic revision.
#[cfg(feature = "dimension-2d")]
#[derive(Clone)]
pub struct ZoneSnapshot2D {
    pub(crate) data: Arc<SnapshotData<ZoneGeometry2D, ZoneBounds2D>>,
}

#[cfg(feature = "dimension-2d")]
impl std::fmt::Debug for ZoneSnapshot2D {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZoneSnapshot2D")
            .field("revision", &self.data.revision)
            .field("zone_count", &self.data.zone_count())
            .finish()
    }
}

#[cfg(feature = "dimension-2d")]
impl ZoneSnapshot2D {
    pub fn revision(&self) -> u64 {
        self.data.revision
    }

    pub fn zone_count(&self) -> usize {
        self.data.zone_count()
    }

    pub fn query(&self, point: Vec2, layers: ZoneLayerMask) -> Result<ZoneQuery2D<'static>, ZoneError> {
        let mut hits = Vec::new();
        evaluate_snapshot_2d(&self.data, point, layers, &mut hits, false)?;
        Ok(ZoneQuery2D {
            snapshot: self.data.clone(),
            point,
            layers,
            hits: HitStorage::Owned(hits),
        })
    }

    pub fn query_into<'a>(
        &self,
        point: Vec2,
        layers: ZoneLayerMask,
        buffer: &'a mut ZoneQueryBuffer,
    ) -> Result<ZoneQuery2D<'a>, ZoneError> {
        evaluate_snapshot_2d(&self.data, point, layers, &mut buffer.hits, true)?;
        Ok(ZoneQuery2D {
            snapshot: self.data.clone(),
            point,
            layers,
            hits: HitStorage::Borrowed(&mut buffer.hits),
        })
    }

    #[doc(hidden)]
    pub fn raw_rows(&self) -> impl Iterator<Item = RawZoneRow<'_, ZoneGeometry2D>> {
        self.data.raw_rows()
    }

    #[doc(hidden)]
    pub fn raw_override<T>(&self, binding: &ZoneType<T>, profile_slot: usize) -> Result<Option<T>, ZoneError> {
        self.data.raw_override(binding, profile_slot)
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[doc(hidden)]
#[derive(Clone, Copy)]
pub struct RawZoneRow<'a, G> {
    pub entity: Entity,
    pub priority: i32,
    pub layers: ZoneLayerMask,
    pub weight: f32,
    pub blend_distance: f32,
    pub falloff: Option<&'a Curve<f32>>,
    pub geometry: Option<&'a Arc<G>>,
    pub profile_slot: usize,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl<G> RawZoneRow<'_, G> {
    /// The factor this zone applies with at `distance` outside its shape, as
    /// a query weighs it.
    pub fn factor(&self, distance: f32) -> f32 {
        falloff(self.weight, self.blend_distance, self.falloff, distance)
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl<G, B> SnapshotData<G, B> {
    fn raw_rows(&self) -> impl Iterator<Item = RawZoneRow<'_, G>> {
        let globals = self.globals.iter().map(|row| RawZoneRow {
            entity: row.entity,
            priority: row.priority,
            layers: ZoneLayerMask::new(row.layers),
            weight: row.weight,
            blend_distance: 0.0,
            falloff: None,
            geometry: None,
            profile_slot: row.profile_slot,
        });
        let bounded = self.bounded.iter().map(|row| RawZoneRow {
            entity: row.entity,
            priority: row.priority,
            layers: ZoneLayerMask::new(row.layers),
            weight: row.weight,
            blend_distance: row.blend_distance,
            falloff: row.falloff.as_deref(),
            geometry: Some(&row.geometry),
            profile_slot: row.profile_slot,
        });
        globals.chain(bounded)
    }

    fn raw_override<T>(&self, binding: &ZoneType<T>, profile_slot: usize) -> Result<Option<T>, ZoneError> {
        crate::resolve::resolve_profile_override(self.resolve_source(), profile_slot, binding)
    }
}

/// Immutable snapshot of all prepared 3D zones at a monotonic revision.
#[cfg(feature = "dimension-3d")]
#[derive(Clone)]
pub struct ZoneSnapshot3D {
    pub(crate) data: Arc<SnapshotData<ZoneGeometry3D, ZoneBounds3D>>,
}

#[cfg(feature = "dimension-3d")]
impl std::fmt::Debug for ZoneSnapshot3D {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZoneSnapshot3D")
            .field("revision", &self.data.revision)
            .field("zone_count", &self.data.zone_count())
            .finish()
    }
}

#[cfg(feature = "dimension-3d")]
impl ZoneSnapshot3D {
    pub fn revision(&self) -> u64 {
        self.data.revision
    }

    pub fn zone_count(&self) -> usize {
        self.data.zone_count()
    }

    pub fn query(&self, point: Vec3, layers: ZoneLayerMask) -> Result<ZoneQuery3D<'static>, ZoneError> {
        let mut hits = Vec::new();
        evaluate_snapshot_3d(&self.data, point, layers, &mut hits, false)?;
        Ok(ZoneQuery3D {
            snapshot: self.data.clone(),
            point,
            layers,
            hits: HitStorage::Owned(hits),
        })
    }

    pub fn query_into<'a>(
        &self,
        point: Vec3,
        layers: ZoneLayerMask,
        buffer: &'a mut ZoneQueryBuffer,
    ) -> Result<ZoneQuery3D<'a>, ZoneError> {
        evaluate_snapshot_3d(&self.data, point, layers, &mut buffer.hits, true)?;
        Ok(ZoneQuery3D {
            snapshot: self.data.clone(),
            point,
            layers,
            hits: HitStorage::Borrowed(&mut buffer.hits),
        })
    }

    #[doc(hidden)]
    pub fn raw_rows(&self) -> impl Iterator<Item = RawZoneRow<'_, ZoneGeometry3D>> {
        self.data.raw_rows()
    }

    #[doc(hidden)]
    pub fn raw_override<T>(&self, binding: &ZoneType<T>, profile_slot: usize) -> Result<Option<T>, ZoneError> {
        self.data.raw_override(binding, profile_slot)
    }
}

/// Evaluated 2D zone query pinned to a point, layer mask, and snapshot revision.
#[cfg(feature = "dimension-2d")]
pub struct ZoneQuery2D<'a> {
    snapshot: Arc<SnapshotData<ZoneGeometry2D, ZoneBounds2D>>,
    point: Vec2,
    layers: ZoneLayerMask,
    hits: HitStorage<'a>,
}

#[cfg(feature = "dimension-2d")]
impl std::fmt::Debug for ZoneQuery2D<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZoneQuery2D")
            .field("point", &self.point)
            .field("layers", &self.layers)
            .field("snapshot_revision", &self.snapshot.revision)
            .field("hit_count", &self.hits.as_slice().len())
            .finish()
    }
}

#[cfg(feature = "dimension-2d")]
impl Clone for ZoneQuery2D<'static> {
    fn clone(&self) -> Self {
        Self {
            snapshot: self.snapshot.clone(),
            point: self.point,
            layers: self.layers,
            hits: self.hits.clone(),
        }
    }
}

#[cfg(feature = "dimension-2d")]
impl PartialEq for ZoneQuery2D<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.snapshot.revision == other.snapshot.revision
            && self.point == other.point
            && self.layers == other.layers
            && self.hits == other.hits
    }
}

#[cfg(feature = "dimension-2d")]
impl ZoneQuery2D<'_> {
    pub fn point(&self) -> Vector2 {
        self.point.to_script()
    }

    pub fn layers(&self) -> ZoneLayerMask {
        self.layers
    }

    pub fn snapshot_revision(&self) -> u64 {
        self.snapshot.revision
    }

    /// The zones covering the point, in the order resolution applies them:
    /// ascending priority, a global zone before a bounded one at a tie.
    pub fn hits(&self) -> impl ExactSizeIterator<Item = ZoneHit> + '_ {
        self.hits.as_slice().iter().map(ZoneHit::from_raw)
    }

    /// Clear `out` and fill it with the zones covering the point, in the
    /// order [`Self::hits`] gives them. Returns how many there are.
    pub fn hits_into(&self, out: &mut Vec<ZoneHit>) -> usize {
        let hits = self.hits.as_slice();
        out.clear();
        out.extend(hits.iter().map(ZoneHit::from_raw));
        hits.len()
    }

    pub fn contributions<T>(
        &self,
        binding: &ZoneType<T>,
        eligibility: Option<&dyn Fn(&T) -> bool>,
    ) -> Result<Vec<ZoneContribution<T>>, ZoneError> {
        collect_contributions(
            self.snapshot.resolve_source(),
            self.hits.as_slice(),
            binding,
            eligibility,
        )
    }

    pub fn resolve<T>(
        &self,
        binding: &ZoneType<T>,
        base: T,
        eligibility: Option<&dyn Fn(&T) -> bool>,
    ) -> Result<T, ZoneError> {
        resolve_contributions(
            self.snapshot.resolve_source(),
            self.hits.as_slice(),
            binding,
            base,
            eligibility,
        )
    }
}

/// Evaluated 3D zone query pinned to a point, layer mask, and snapshot revision.
#[cfg(feature = "dimension-3d")]
pub struct ZoneQuery3D<'a> {
    snapshot: Arc<SnapshotData<ZoneGeometry3D, ZoneBounds3D>>,
    point: Vec3,
    layers: ZoneLayerMask,
    hits: HitStorage<'a>,
}

#[cfg(feature = "dimension-3d")]
impl std::fmt::Debug for ZoneQuery3D<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZoneQuery3D")
            .field("point", &self.point)
            .field("layers", &self.layers)
            .field("snapshot_revision", &self.snapshot.revision)
            .field("hit_count", &self.hits.as_slice().len())
            .finish()
    }
}

#[cfg(feature = "dimension-3d")]
impl Clone for ZoneQuery3D<'static> {
    fn clone(&self) -> Self {
        Self {
            snapshot: self.snapshot.clone(),
            point: self.point,
            layers: self.layers,
            hits: self.hits.clone(),
        }
    }
}

#[cfg(feature = "dimension-3d")]
impl PartialEq for ZoneQuery3D<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.snapshot.revision == other.snapshot.revision
            && self.point == other.point
            && self.layers == other.layers
            && self.hits == other.hits
    }
}

#[cfg(feature = "dimension-3d")]
impl ZoneQuery3D<'_> {
    pub fn point(&self) -> Vector3 {
        self.point.to_script()
    }

    pub fn layers(&self) -> ZoneLayerMask {
        self.layers
    }

    pub fn snapshot_revision(&self) -> u64 {
        self.snapshot.revision
    }

    /// The zones covering the point, in the order resolution applies them:
    /// ascending priority, a global zone before a bounded one at a tie.
    pub fn hits(&self) -> impl ExactSizeIterator<Item = ZoneHit> + '_ {
        self.hits.as_slice().iter().map(ZoneHit::from_raw)
    }

    /// Clear `out` and fill it with the zones covering the point, in the
    /// order [`Self::hits`] gives them. Returns how many there are.
    pub fn hits_into(&self, out: &mut Vec<ZoneHit>) -> usize {
        let hits = self.hits.as_slice();
        out.clear();
        out.extend(hits.iter().map(ZoneHit::from_raw));
        hits.len()
    }

    pub fn contributions<T>(
        &self,
        binding: &ZoneType<T>,
        eligibility: Option<&dyn Fn(&T) -> bool>,
    ) -> Result<Vec<ZoneContribution<T>>, ZoneError> {
        collect_contributions(
            self.snapshot.resolve_source(),
            self.hits.as_slice(),
            binding,
            eligibility,
        )
    }

    pub fn resolve<T>(
        &self,
        binding: &ZoneType<T>,
        base: T,
        eligibility: Option<&dyn Fn(&T) -> bool>,
    ) -> Result<T, ZoneError> {
        resolve_contributions(
            self.snapshot.resolve_source(),
            self.hits.as_slice(),
            binding,
            base,
            eligibility,
        )
    }
}

/// Shared tagged zone query carried by render outputs and dimension-neutral
/// features.
#[derive(Debug, Clone, PartialEq)]
pub enum ZoneQuery {
    #[cfg(feature = "dimension-2d")]
    Query2D(ZoneQuery2D<'static>),
    #[cfg(feature = "dimension-3d")]
    Query3D(ZoneQuery3D<'static>),
}

impl ZoneQuery {
    pub fn dimension(&self) -> ZoneDimension {
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        match *self {}
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        match self {
            #[cfg(feature = "dimension-2d")]
            Self::Query2D(_) => ZoneDimension::TwoD,
            #[cfg(feature = "dimension-3d")]
            Self::Query3D(_) => ZoneDimension::ThreeD,
        }
    }

    /// Unwraps a 2D zone query when this tagged view holds 2D data.
    #[cfg(feature = "dimension-2d")]
    pub(crate) fn unwrap_2d(self) -> Option<ZoneQuery2D<'static>> {
        match self {
            Self::Query2D(query) => Some(query),
            #[cfg(feature = "dimension-3d")]
            Self::Query3D(_) => None,
        }
    }

    /// Unwraps a 3D zone query when this tagged view holds 3D data.
    #[cfg(feature = "dimension-3d")]
    pub(crate) fn unwrap_3d(self) -> Option<ZoneQuery3D<'static>> {
        match self {
            #[cfg(feature = "dimension-2d")]
            Self::Query2D(_) => None,
            Self::Query3D(query) => Some(query),
        }
    }

    pub(crate) fn query_layers(&self) -> ZoneLayerMask {
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        match *self {}
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        match self {
            #[cfg(feature = "dimension-2d")]
            Self::Query2D(query) => query.layers(),
            #[cfg(feature = "dimension-3d")]
            Self::Query3D(query) => query.layers(),
        }
    }

    pub(crate) fn query_snapshot_revision(&self) -> u64 {
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        match *self {}
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        match self {
            #[cfg(feature = "dimension-2d")]
            Self::Query2D(query) => query.snapshot_revision(),
            #[cfg(feature = "dimension-3d")]
            Self::Query3D(query) => query.snapshot_revision(),
        }
    }

    /// The zones covering the point, in the order resolution applies them.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub fn hits(&self) -> impl ExactSizeIterator<Item = ZoneHit> + '_ {
        self.raw_hits().iter().map(ZoneHit::from_raw)
    }

    /// Clear `out` and fill it with the zones covering the point, in the
    /// order [`Self::hits`] gives them. Returns how many there are.
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub fn hits_into(&self, out: &mut Vec<ZoneHit>) -> usize {
        let hits = self.raw_hits();
        out.clear();
        out.extend(hits.iter().map(ZoneHit::from_raw));
        hits.len()
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    fn raw_hits(&self) -> &[RawZoneHit] {
        match self {
            #[cfg(feature = "dimension-2d")]
            Self::Query2D(query) => query.hits.as_slice(),
            #[cfg(feature = "dimension-3d")]
            Self::Query3D(query) => query.hits.as_slice(),
        }
    }

    pub fn contributions<T>(
        &self,
        binding: &ZoneType<T>,
        eligibility: Option<&dyn Fn(&T) -> bool>,
    ) -> Result<Vec<ZoneContribution<T>>, ZoneError> {
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        {
            let _ = (binding, eligibility);
            match *self {}
        }
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        match self {
            #[cfg(feature = "dimension-2d")]
            Self::Query2D(query) => query.contributions(binding, eligibility),
            #[cfg(feature = "dimension-3d")]
            Self::Query3D(query) => query.contributions(binding, eligibility),
        }
    }

    pub fn resolve<T>(
        &self,
        binding: &ZoneType<T>,
        base: T,
        eligibility: Option<&dyn Fn(&T) -> bool>,
    ) -> Result<T, ZoneError> {
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        {
            let _ = (binding, base, eligibility);
            match *self {}
        }
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        match self {
            #[cfg(feature = "dimension-2d")]
            Self::Query2D(query) => query.resolve(binding, base, eligibility),
            #[cfg(feature = "dimension-3d")]
            Self::Query3D(query) => query.resolve(binding, base, eligibility),
        }
    }

    pub(crate) fn resolve_typed_override<T: crate::ZoneOverride>(&self, base: T) -> Result<T, ZoneError> {
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        {
            let _ = base;
            match *self {}
        }
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            let registry_state = match self {
                #[cfg(feature = "dimension-2d")]
                Self::Query2D(query) => query.snapshot.registry.as_ref(),
                #[cfg(feature = "dimension-3d")]
                Self::Query3D(query) => query.snapshot.registry.as_ref(),
            };
            let Some(state) = registry_state else {
                return Ok(base);
            };
            let binding = crate::ZoneOverrideRegistry { state: state.clone() }.bind_typed::<T>()?;
            self.resolve(&binding, base, None)
        }
    }
}
