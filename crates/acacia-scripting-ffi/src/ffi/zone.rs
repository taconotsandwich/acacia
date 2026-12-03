//! The authored fields of a `Zone2D` and a `Zone3D`, plus prepared geometry
//! handles, across the scripting boundary.
//!
//! Component setters validate before they write and never insert a missing
//! component. Geometry handles are world-scoped and generation-checked.

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
mod geometry;
#[cfg(feature = "dimension-2d")]
mod zone2d;
#[cfg(feature = "dimension-3d")]
mod zone3d;

#[cfg(feature = "dimension-2d")]
pub use geometry::{
    acacia_zone_geometry2d_bounds, acacia_zone_geometry2d_prepare, acacia_zone_geometry2d_project,
    acacia_zone_geometry2d_release,
};
#[cfg(feature = "dimension-3d")]
pub use geometry::{
    acacia_zone_geometry3d_bounds, acacia_zone_geometry3d_prepare, acacia_zone_geometry3d_project,
    acacia_zone_geometry3d_release,
};
#[cfg(feature = "dimension-2d")]
pub use zone2d::{acacia_zone2d_get, acacia_zone2d_get_points, acacia_zone2d_set};
#[cfg(feature = "dimension-3d")]
pub use zone3d::{acacia_zone3d_get, acacia_zone3d_get_points, acacia_zone3d_set};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use std::collections::BTreeMap;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::{AssetId, AssetRef, Entity};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::{Resource, World};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_loader::Handle;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::abi::{ArgError, In, Out, required};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::ffi::access::{read_world, write_world};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_scripting_core::{FfiEntity, StatusCode, report};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_zone::{ZoneError, ZoneProfile};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[derive(Default)]
struct ZoneRevisions {
    #[cfg(feature = "dimension-2d")]
    seq_2d: BTreeMap<Entity, u64>,
    #[cfg(feature = "dimension-3d")]
    seq_3d: BTreeMap<Entity, u64>,
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl Resource for ZoneRevisions {}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl ZoneRevisions {
    #[cfg(feature = "dimension-2d")]
    fn seq_2d(&self, entity: Entity) -> u64 {
        self.seq_2d.get(&entity).copied().unwrap_or(0)
    }

    #[cfg(feature = "dimension-2d")]
    fn bump_2d(&mut self, entity: Entity) {
        let entry = self.seq_2d.entry(entity).or_insert(0);
        *entry = entry.wrapping_add(1);
    }

    #[cfg(feature = "dimension-3d")]
    fn seq_3d(&self, entity: Entity) -> u64 {
        self.seq_3d.get(&entity).copied().unwrap_or(0)
    }

    #[cfg(feature = "dimension-3d")]
    fn bump_3d(&mut self, entity: Entity) {
        let entry = self.seq_3d.entry(entity).or_insert(0);
        *entry = entry.wrapping_add(1);
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
const FNV_PRIME: u64 = 0x0100_0000_01b3;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn fnv_write(hash: &mut u64, bytes: &[u8]) {
    for &byte in bytes {
        *hash ^= u64::from(byte);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn combine_revision(seq: u64, fingerprint: u64) -> u64 {
    (seq.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ fingerprint) | 1
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn profile_bytes(profile: &Handle<ZoneProfile>) -> [u8; 16] {
    AssetRef::<ZoneProfile>::new(profile.id()).to_bytes()
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn profile_id(bytes: [u8; 16]) -> AssetId {
    AssetRef::<ZoneProfile>::from_bytes(bytes).id()
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn zone_error(err: ZoneError) -> StatusCode {
    set_last_error(&err.to_string());
    StatusCode::InvalidArgument
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn read_zone_with_world<Z: 'static>(
    entity: FfiEntity,
    missing: &str,
    f: impl FnOnce(&World, Entity, &Z) -> StatusCode,
) -> StatusCode {
    let entity = Entity::from(entity);
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(zone) = world.get_component::<Z>(entity) else {
            set_last_error(missing);
            return StatusCode::ComponentNotFound;
        };
        f(world, entity, &zone)
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn read_zone<Z: 'static, F>(
    entity: FfiEntity,
    out: Out<'_, F>,
    missing: &str,
    encode: impl FnOnce(&World, Entity, &Z) -> F,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    read_zone_with_world::<Z>(entity, missing, |world, entity, zone| {
        out.write(encode(world, entity, zone));
        StatusCode::Ok
    })
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
trait ZoneFfiComponent: Sized + 'static {
    type Raw: Copy;
    type Point;
    type Shape;
    const MISSING: &'static str;

    fn decode(raw: &Self::Raw, points: &[Self::Point]) -> Result<Self::Shape, StatusCode>;
    fn current_profile(zone: &Self) -> AssetId;
    fn raw_profile(raw: &Self::Raw) -> [u8; 16];
    fn apply(zone: &mut Self, shape: Self::Shape, raw: &Self::Raw, profile: Option<Handle<ZoneProfile>>);
    fn bump_rev(revisions: &mut ZoneRevisions, entity: Entity);
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn set_zone<Z: ZoneFfiComponent>(entity: FfiEntity, data: In<'_, Z::Raw>, points: &[Z::Point]) -> StatusCode {
    let data = match required(data) {
        Ok(data) => *data,
        Err(err) => return report("data", err),
    };
    let shape = match Z::decode(&data, points) {
        Ok(shape) => shape,
        Err(status) => return status,
    };
    let entity = Entity::from(entity);
    write_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(current) = world.get_component::<Z>(entity).map(|zone| Z::current_profile(&zone)) else {
            set_last_error(Z::MISSING);
            return StatusCode::ComponentNotFound;
        };
        let next_profile = profile_id(Z::raw_profile(&data));
        let handle = (current != next_profile).then(|| ZoneProfile::load(world, next_profile));
        let Some(zone) = world.get_component_mut::<Z>(entity) else {
            set_last_error(Z::MISSING);
            return StatusCode::ComponentNotFound;
        };
        Z::apply(zone, shape, &data, handle);
        if world.get_resource::<ZoneRevisions>().is_none() {
            world.insert_resource(ZoneRevisions::default());
        }
        if let Some(revisions) = world.get_resource_mut::<ZoneRevisions>() {
            Z::bump_rev(revisions, entity);
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn invalid_shape<T>(message: &str) -> Result<T, StatusCode> {
    set_last_error(message);
    Err(StatusCode::InvalidArgument)
}
