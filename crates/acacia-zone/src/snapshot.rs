#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::ToGlam;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use std::collections::{BTreeMap, BTreeSet, HashMap};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use std::marker::PhantomData;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use std::sync::{Arc, Mutex};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::{AssetId, AssetState, ComponentTypeId, Entity};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_curve::Curve;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::change_detection::ChangeReader;
use acacia_ecs::layers::ZoneLayerNames;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::world::ComponentHook;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::{Active, Added, Changed, Component, Deactivated, EnableableComponent, IncludeInactive};
use acacia_ecs::{Resource, World};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_loader::Handle;
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::Vec3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::query::{BoundedZoneRow, GlobalZoneRow, SnapshotData};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::registry::Inventory;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::resolve::{CompiledProfile, WarnedConflicts, warn_dropped};
#[cfg(feature = "dimension-2d")]
use crate::{Zone2D, ZoneBounds2D, ZoneGeometry2D, ZoneShape2D, ZoneSnapshot2D};
#[cfg(feature = "dimension-3d")]
use crate::{Zone3D, ZoneBounds3D, ZoneGeometry3D, ZoneShape3D, ZoneSnapshot3D};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::{ZoneOverrideRegistry, ZoneProfile};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
enum PreparedShape<G, B> {
    Global,
    Bounded { geometry: Arc<G>, expanded_bounds: B },
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
struct CachedZoneRow<G, B> {
    entity: Entity,
    priority: i32,
    layers: u32,
    weight: f32,
    blend_distance: f32,
    falloff: Option<Arc<Curve<f32>>>,
    shape: PreparedShape<G, B>,
    profile_handle: Handle<ZoneProfile>,
    profile_id: AssetId,
    last_profile_state: AssetState,
    last_profile_rev: Option<u64>,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
trait PreparedDimension: 'static {
    type ZoneComp: EnableableComponent;
    type TransformComp: Component;
    type Geom: Send + Sync + 'static;
    type Bounds: Clone + Send + Sync + 'static;

    fn is_global(zone: &Self::ZoneComp) -> bool;
    fn priority(zone: &Self::ZoneComp) -> i32;
    fn blend_distance(zone: &Self::ZoneComp) -> f32;
    fn falloff(zone: &Self::ZoneComp) -> Option<&Curve<f32>>;
    fn weight(zone: &Self::ZoneComp) -> f32;
    fn layers(zone: &Self::ZoneComp) -> u32;
    fn profile(zone: &Self::ZoneComp) -> &Handle<ZoneProfile>;
    fn prepare_bounded(
        entity: Entity,
        zone: &Self::ZoneComp,
        transform: &Self::TransformComp,
        blend_distance: f32,
    ) -> Option<(Arc<Self::Geom>, Self::Bounds)>;
}

#[cfg(feature = "dimension-2d")]
struct Dim2D;

#[cfg(feature = "dimension-2d")]
impl PreparedDimension for Dim2D {
    type ZoneComp = Zone2D;
    type TransformComp = acacia_ecs::WorldTransform2D;
    type Geom = ZoneGeometry2D;
    type Bounds = ZoneBounds2D;

    fn is_global(zone: &Self::ZoneComp) -> bool {
        matches!(zone.shape, ZoneShape2D::Global)
    }
    fn priority(zone: &Self::ZoneComp) -> i32 {
        zone.priority
    }
    fn blend_distance(zone: &Self::ZoneComp) -> f32 {
        zone.blend_distance
    }
    fn falloff(zone: &Self::ZoneComp) -> Option<&Curve<f32>> {
        zone.falloff.as_ref()
    }
    fn weight(zone: &Self::ZoneComp) -> f32 {
        zone.weight
    }
    fn layers(zone: &Self::ZoneComp) -> u32 {
        zone.layers
    }
    fn profile(zone: &Self::ZoneComp) -> &Handle<ZoneProfile> {
        &zone.profile
    }
    fn prepare_bounded(
        entity: Entity,
        zone: &Self::ZoneComp,
        transform: &Self::TransformComp,
        blend_distance: f32,
    ) -> Option<(Arc<Self::Geom>, Self::Bounds)> {
        let geometry = match ZoneGeometry2D::prepare(
            &zone.shape,
            transform.position().to_glam(),
            transform.rotation(),
            transform.scale().to_glam(),
        ) {
            Ok(geom) => Arc::new(geom),
            Err(err) => {
                tracing::warn!(target: "acacia_zone", zone = ?entity, %err, "omitting invalid 2D zone geometry");
                return None;
            }
        };
        let bounds = geometry.bounds()?;
        let expand = Vec2::splat(blend_distance);
        let expanded = ZoneBounds2D::new(bounds.min - expand, bounds.max + expand);
        if !expanded.min.is_finite() || !expanded.max.is_finite() {
            tracing::warn!(target: "acacia_zone", zone = ?entity, "omitting 2D zone with nonfinite expanded bounds");
            return None;
        }
        Some((geometry, expanded))
    }
}

#[cfg(feature = "dimension-3d")]
struct Dim3D;

#[cfg(feature = "dimension-3d")]
impl PreparedDimension for Dim3D {
    type ZoneComp = Zone3D;
    type TransformComp = acacia_ecs::WorldTransform3D;
    type Geom = ZoneGeometry3D;
    type Bounds = ZoneBounds3D;

    fn is_global(zone: &Self::ZoneComp) -> bool {
        matches!(zone.shape, ZoneShape3D::Global)
    }
    fn priority(zone: &Self::ZoneComp) -> i32 {
        zone.priority
    }
    fn blend_distance(zone: &Self::ZoneComp) -> f32 {
        zone.blend_distance
    }
    fn falloff(zone: &Self::ZoneComp) -> Option<&Curve<f32>> {
        zone.falloff.as_ref()
    }
    fn weight(zone: &Self::ZoneComp) -> f32 {
        zone.weight
    }
    fn layers(zone: &Self::ZoneComp) -> u32 {
        zone.layers
    }
    fn profile(zone: &Self::ZoneComp) -> &Handle<ZoneProfile> {
        &zone.profile
    }
    fn prepare_bounded(
        entity: Entity,
        zone: &Self::ZoneComp,
        transform: &Self::TransformComp,
        blend_distance: f32,
    ) -> Option<(Arc<Self::Geom>, Self::Bounds)> {
        let geometry = match ZoneGeometry3D::prepare(
            &zone.shape,
            transform.position().to_glam(),
            transform.rotation().to_glam(),
            transform.scale().to_glam(),
        ) {
            Ok(geom) => Arc::new(geom),
            Err(err) => {
                tracing::warn!(target: "acacia_zone", zone = ?entity, %err, "omitting invalid 3D zone geometry");
                return None;
            }
        };
        let bounds = geometry.bounds()?;
        let expand = Vec3::splat(blend_distance);
        let expanded = ZoneBounds3D::new(bounds.min - expand, bounds.max + expand);
        if !expanded.min.is_finite() || !expanded.max.is_finite() {
            tracing::warn!(target: "acacia_zone", zone = ?entity, "omitting 3D zone with nonfinite expanded bounds");
            return None;
        }
        Some((geometry, expanded))
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
struct DimensionTracker<D: PreparedDimension> {
    zone_added: ChangeReader,
    zone_changed: ChangeReader,
    zone_deactivated: ChangeReader,
    tx_added: ChangeReader,
    tx_changed: ChangeReader,
    tx_deactivated: ChangeReader,
    hook_dirty: Arc<Mutex<BTreeSet<Entity>>>,
    last_structural_epoch: u64,
    last_registry_epoch: u64,
    rows: BTreeMap<Entity, CachedZoneRow<D::Geom, D::Bounds>>,
    /// The profile revision and registry epoch whose dropped values were last
    /// reported for each zone.
    warned_profiles: HashMap<Entity, (u64, u64)>,
    snapshot: Arc<SnapshotData<D::Geom, D::Bounds>>,
    revision: u64,
    _marker: PhantomData<fn() -> D>,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl<D: PreparedDimension> DimensionTracker<D> {
    fn new(world: &mut World, registry_state: Option<Arc<std::sync::RwLock<crate::registry::RegistryState>>>) -> Self {
        let hook_dirty = Arc::new(Mutex::new(BTreeSet::new()));
        let push_dirty = |queue: &Arc<Mutex<BTreeSet<Entity>>>, label: &'static str| ComponentHook {
            label,
            callback: {
                let queue = queue.clone();
                Arc::new(move |_world, entity| {
                    queue.lock().expect("zone hook dirty set poisoned").insert(entity);
                })
            },
        };
        world.on_add(
            ComponentTypeId::of::<D::ZoneComp>(),
            push_dirty(&hook_dirty, "zone_on_add"),
        );
        world.on_remove(
            ComponentTypeId::of::<D::ZoneComp>(),
            push_dirty(&hook_dirty, "zone_on_remove"),
        );
        world.on_add(
            ComponentTypeId::of::<D::TransformComp>(),
            push_dirty(&hook_dirty, "zone_tx_on_add"),
        );
        world.on_remove(
            ComponentTypeId::of::<D::TransformComp>(),
            push_dirty(&hook_dirty, "zone_tx_on_remove"),
        );

        let snapshot = Arc::new(SnapshotData {
            revision: 0,
            registry: registry_state,
            inventory: Arc::default(),
            profiles: Vec::new(),
            globals: Vec::new(),
            bounded: Vec::new(),
            warned: WarnedConflicts::default(),
        });

        Self {
            zone_added: ChangeReader::from_start(),
            zone_changed: ChangeReader::from_start(),
            zone_deactivated: ChangeReader::from_start(),
            tx_added: ChangeReader::from_start(),
            tx_changed: ChangeReader::from_start(),
            tx_deactivated: ChangeReader::from_start(),
            hook_dirty,
            last_structural_epoch: world.structural_epoch(),
            last_registry_epoch: 0,
            rows: BTreeMap::new(),
            warned_profiles: HashMap::new(),
            snapshot,
            revision: 0,
            _marker: PhantomData,
        }
    }

    fn prepare(
        &mut self,
        world: &World,
        registry: Option<&ZoneOverrideRegistry>,
        inventory: &Arc<Inventory>,
        allow_unknown_types: bool,
    ) {
        let mut dirty = {
            let mut guard = self.hook_dirty.lock().expect("zone hook dirty set poisoned");
            std::mem::take(&mut *guard)
        };

        world.query_each_tracked::<Entity, Active, Added<D::ZoneComp>>(&mut self.zone_added, |entity| {
            dirty.insert(entity);
        });
        world.query_each_tracked::<Entity, Active, Changed<D::ZoneComp>>(&mut self.zone_changed, |entity| {
            dirty.insert(entity);
        });
        world.query_each_tracked::<Entity, IncludeInactive, Deactivated<D::ZoneComp>>(
            &mut self.zone_deactivated,
            |(_, entity)| {
                dirty.insert(entity);
            },
        );

        world.query_each_tracked::<Entity, Active, Added<D::TransformComp>>(&mut self.tx_added, |entity| {
            if self.rows.contains_key(&entity) || world.get_component::<D::ZoneComp>(entity).is_some() {
                dirty.insert(entity);
            }
        });
        world.query_each_tracked::<Entity, Active, Changed<D::TransformComp>>(&mut self.tx_changed, |entity| {
            if self.rows.contains_key(&entity) || world.get_component::<D::ZoneComp>(entity).is_some() {
                dirty.insert(entity);
            }
        });
        world.query_each_tracked::<Entity, IncludeInactive, Deactivated<D::TransformComp>>(
            &mut self.tx_deactivated,
            |(_, entity)| {
                if self.rows.contains_key(&entity) || world.get_component::<D::ZoneComp>(entity).is_some() {
                    dirty.insert(entity);
                }
            },
        );

        let structural_epoch = world.structural_epoch();
        if structural_epoch != self.last_structural_epoch {
            self.last_structural_epoch = structural_epoch;
            for (&entity, row) in &self.rows {
                if world.query_one::<&D::ZoneComp, Active, ()>(entity).is_none()
                    || (!matches!(row.shape, PreparedShape::Global)
                        && world.query_one::<&D::TransformComp, Active, ()>(entity).is_none())
                {
                    dirty.insert(entity);
                }
            }
        }

        let registry_changed = inventory.epoch != self.last_registry_epoch;
        let mut profiles_changed = false;
        if !dirty.is_empty() || registry_changed || !self.rows.is_empty() {
            for row in self.rows.values() {
                if dirty.contains(&row.entity) {
                    continue;
                }
                let state = row.profile_handle.state();
                let rev = row.profile_handle.get().map(|p| p.snapshot_revision());
                if state != row.last_profile_state || rev != row.last_profile_rev {
                    profiles_changed = true;
                    break;
                }
            }
        }

        if dirty.is_empty() && !registry_changed && !profiles_changed {
            return;
        }

        for entity in dirty {
            let Some(zone_row) = world.query_one::<&D::ZoneComp, Active, ()>(entity) else {
                self.rows.remove(&entity);
                continue;
            };
            let tx_row = world.query_one::<&D::TransformComp, Active, ()>(entity);
            let zone = zone_row.get();
            let transform = tx_row.as_ref().map(|row| row.get());
            match prepare_row::<D>(entity, zone, transform) {
                Some(row) => {
                    self.rows.insert(entity, row);
                }
                None => {
                    self.rows.remove(&entity);
                }
            }
        }

        let mut compiled_profiles: Vec<CompiledProfile> = Vec::new();
        let mut profile_slots: HashMap<(AssetId, u64), usize> = HashMap::new();
        let mut globals = Vec::new();
        let mut bounded = Vec::new();

        for row in self.rows.values_mut() {
            let state = row.profile_handle.state();
            let loaded = row.profile_handle.get();
            let rev = loaded.as_ref().map(|p| p.snapshot_revision());
            if state == AssetState::Missing && state != row.last_profile_state {
                tracing::warn!(
                    target: "acacia_zone",
                    zone = ?row.entity,
                    profile = ?row.profile_id,
                    "zone profile is missing; keeping geometry with empty overrides"
                );
            }
            row.last_profile_state = state;
            row.last_profile_rev = rev;

            let profile_slot = resolve_profile_slot(
                row.entity,
                row.profile_id,
                loaded.as_deref(),
                inventory,
                allow_unknown_types,
                &mut profile_slots,
                &mut compiled_profiles,
            );

            let compiled = &compiled_profiles[profile_slot];
            let seen = (compiled.revision, inventory.epoch);
            if !compiled.dropped.is_empty() && self.warned_profiles.insert(row.entity, seen) != Some(seen) {
                for dropped in compiled.dropped.iter() {
                    let field = dropped.error.field.as_deref().unwrap_or_default();
                    warn_dropped(row.entity, row.profile_id, field, &dropped.value, &dropped.error);
                }
            }

            match &row.shape {
                PreparedShape::Global => globals.push(GlobalZoneRow {
                    entity: row.entity,
                    priority: row.priority,
                    layers: row.layers,
                    weight: row.weight,
                    profile_slot,
                }),
                PreparedShape::Bounded {
                    geometry,
                    expanded_bounds,
                } => bounded.push(BoundedZoneRow {
                    entity: row.entity,
                    priority: row.priority,
                    layers: row.layers,
                    weight: row.weight,
                    blend_distance: row.blend_distance,
                    falloff: row.falloff.clone(),
                    expanded_bounds: expanded_bounds.clone(),
                    geometry: geometry.clone(),
                    profile_slot,
                }),
            }
        }

        self.warned_profiles.retain(|entity, _| self.rows.contains_key(entity));
        self.last_registry_epoch = inventory.epoch;
        self.revision = self.revision.checked_add(1).expect("zone snapshot revision overflow");
        self.snapshot = Arc::new(SnapshotData {
            revision: self.revision,
            registry: registry.map(|reg| reg.state.clone()),
            inventory: inventory.clone(),
            profiles: compiled_profiles,
            globals,
            bounded,
            warned: self.snapshot.warned.clone(),
        });
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn prepare_row<D: PreparedDimension>(
    entity: Entity,
    zone: &D::ZoneComp,
    transform: Option<&D::TransformComp>,
) -> Option<CachedZoneRow<D::Geom, D::Bounds>> {
    let raw_weight = D::weight(zone);
    let raw_blend = D::blend_distance(zone);
    if !raw_weight.is_finite() || !raw_blend.is_finite() {
        tracing::warn!(
            target: "acacia_zone",
            zone = ?entity,
            weight = raw_weight,
            blend_distance = raw_blend,
            "omitting zone with nonfinite weight or blend distance"
        );
        return None;
    }

    let weight = if !(0.0..=1.0).contains(&raw_weight) {
        tracing::warn!(
            target: "acacia_zone",
            zone = ?entity,
            weight = raw_weight,
            "clamping finite zone weight to [0, 1]"
        );
        raw_weight.clamp(0.0, 1.0)
    } else {
        raw_weight
    };

    let blend_distance = if raw_blend < 0.0 {
        tracing::warn!(
            target: "acacia_zone",
            zone = ?entity,
            blend_distance = raw_blend,
            "treating negative finite zone blend distance as hard edge 0"
        );
        0.0
    } else {
        raw_blend
    };

    let falloff = D::falloff(zone).and_then(|curve| match acacia_curve::engine::curve_validate_normalized(curve) {
        Ok(()) => Some(Arc::new(curve.clone())),
        Err(error) => {
            tracing::warn!(
                target: "acacia_zone",
                zone = ?entity,
                %error,
                "fading zone linearly: its falloff is not a curve normalized over [0, 1]"
            );
            None
        }
    });

    let shape = if D::is_global(zone) {
        PreparedShape::Global
    } else {
        let Some(transform) = transform else {
            tracing::warn!(
                target: "acacia_zone",
                zone = ?entity,
                "omitting finite zone without an active dimensional global transform"
            );
            return None;
        };
        let (geometry, expanded_bounds) = D::prepare_bounded(entity, zone, transform, blend_distance)?;
        PreparedShape::Bounded {
            geometry,
            expanded_bounds,
        }
    };

    let profile = D::profile(zone).clone();
    let profile_id = profile.id();
    let last_profile_state = profile.state();
    let last_profile_rev = profile.get().map(|p| p.snapshot_revision());

    Some(CachedZoneRow {
        entity,
        priority: D::priority(zone),
        layers: D::layers(zone),
        weight,
        blend_distance,
        falloff,
        shape,
        profile_handle: profile,
        profile_id,
        last_profile_state,
        last_profile_rev,
    })
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn resolve_profile_slot(
    entity: Entity,
    profile_id: AssetId,
    loaded: Option<&ZoneProfile>,
    inventory: &Arc<Inventory>,
    allow_unknown_types: bool,
    profile_slots: &mut HashMap<(AssetId, u64), usize>,
    compiled_profiles: &mut Vec<CompiledProfile>,
) -> usize {
    let Some(profile) = loaded else {
        let key = (profile_id, 0);
        if let Some(&slot) = profile_slots.get(&key) {
            return slot;
        }
        let slot = compiled_profiles.len();
        compiled_profiles.push(CompiledProfile {
            profile_id,
            inventory_epoch: inventory.epoch,
            blocks: Arc::default(),
            revision: 0,
            dropped: Arc::default(),
        });
        profile_slots.insert(key, slot);
        return slot;
    };

    let rev = profile.snapshot_revision();
    let key = (profile_id, rev);
    if let Some(&slot) = profile_slots.get(&key) {
        return slot;
    }

    let (blocks, dropped) = match profile.snapshot_blocks(inventory, allow_unknown_types) {
        Ok(compiled) => compiled,
        Err(err) => {
            tracing::warn!(
                target: "acacia_zone",
                zone = ?entity,
                profile = ?profile_id,
                %err,
                "zone profile failed preparation; keeping geometry with empty overrides"
            );
            Default::default()
        }
    };

    let slot = compiled_profiles.len();
    compiled_profiles.push(CompiledProfile {
        profile_id,
        inventory_epoch: inventory.epoch,
        blocks,
        revision: rev,
        dropped,
    });
    profile_slots.insert(key, slot);
    slot
}

/// The world's zones as scripts see them: the committed 2D and 3D snapshots
/// that point queries read, and the zone layer names as of the last prepare.
/// A world resource that the engine installs and prepares; a script reaches
/// it through the script context.
pub struct Zones {
    #[cfg(feature = "dimension-2d")]
    dim_2d: DimensionTracker<Dim2D>,
    #[cfg(feature = "dimension-3d")]
    dim_3d: DimensionTracker<Dim3D>,
    layer_names: ZoneLayerNames,
}

impl Resource for Zones {}

impl Zones {
    pub(crate) fn install(world: &mut World) {
        if world.get_resource::<Self>().is_some() {
            return;
        }
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        let registry_state = world.get_resource::<ZoneOverrideRegistry>().map(|r| r.state.clone());
        #[cfg(feature = "dimension-2d")]
        let dim_2d = DimensionTracker::<Dim2D>::new(world, registry_state.clone());
        #[cfg(feature = "dimension-3d")]
        let dim_3d = DimensionTracker::<Dim3D>::new(world, registry_state);
        let layer_names = world
            .get_resource::<ZoneLayerNames>()
            .map(|names| names.clone())
            .unwrap_or_default();
        world.insert_resource(Self {
            #[cfg(feature = "dimension-2d")]
            dim_2d,
            #[cfg(feature = "dimension-3d")]
            dim_3d,
            layer_names,
        });
    }

    pub(crate) fn prepare(world: &mut World) {
        let Some(mut state) = world.remove_resource::<Self>() else {
            return;
        };
        if let Some(names) = world.get_resource::<ZoneLayerNames>()
            && *names != state.layer_names
        {
            state.layer_names = names.clone();
        }
        #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
        {
            let registry = world.get_resource::<ZoneOverrideRegistry>().map(|r| r.clone());
            let (inventory, allow_unknown) = registry.as_ref().map_or_else(
                || (Arc::default(), cfg!(feature = "authoring")),
                |reg| {
                    let guard = reg.state.read().expect("zone registry poisoned");
                    (guard.inventory.clone(), guard.allow_unknown_types)
                },
            );
            #[cfg(feature = "dimension-2d")]
            state
                .dim_2d
                .prepare(world, registry.as_ref(), &inventory, allow_unknown);
            #[cfg(feature = "dimension-3d")]
            state
                .dim_3d
                .prepare(world, registry.as_ref(), &inventory, allow_unknown);
        }
        world.insert_resource(state);
    }

    pub(crate) fn layer_names(&self) -> &ZoneLayerNames {
        &self.layer_names
    }

    #[cfg(feature = "dimension-2d")]
    pub(crate) fn snapshot_2d(&self) -> ZoneSnapshot2D {
        ZoneSnapshot2D {
            data: self.dim_2d.snapshot.clone(),
        }
    }

    #[cfg(feature = "dimension-3d")]
    pub(crate) fn snapshot_3d(&self) -> ZoneSnapshot3D {
        ZoneSnapshot3D {
            data: self.dim_3d.snapshot.clone(),
        }
    }
}

/// Acquires the latest committed 2D zone snapshot without scanning ECS.
#[cfg(feature = "dimension-2d")]
pub(crate) fn snapshot_2d(world: &World) -> ZoneSnapshot2D {
    world.get_resource::<Zones>().map_or_else(
        || ZoneSnapshot2D {
            data: SnapshotData::empty(),
        },
        |state| state.snapshot_2d(),
    )
}

/// Acquires the latest committed 3D zone snapshot without scanning ECS.
#[cfg(feature = "dimension-3d")]
pub(crate) fn snapshot_3d(world: &World) -> ZoneSnapshot3D {
    world.get_resource::<Zones>().map_or_else(
        || ZoneSnapshot3D {
            data: SnapshotData::empty(),
        },
        |state| state.snapshot_3d(),
    )
}
