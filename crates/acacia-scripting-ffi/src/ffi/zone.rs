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
pub use zone2d::{
    acacia_zone2d_get, acacia_zone2d_get_falloff, acacia_zone2d_get_points, acacia_zone2d_set,
    acacia_zone2d_set_falloff,
};
#[cfg(feature = "dimension-3d")]
pub use zone3d::{
    acacia_zone3d_get, acacia_zone3d_get_falloff, acacia_zone3d_get_points, acacia_zone3d_set,
    acacia_zone3d_set_falloff,
};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use std::collections::BTreeMap;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::ffi::curve::{FfiCurveKey, normalized_scalar_curve_from_ffi, scalar_key_to_ffi};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::{AssetId, Entity};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_curve::Curve;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::{Resource, World};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ffi_abi::{ArgError, In, Out, query_out_slice, required, write_iter};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_loader::Handle;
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
    *acacia_core::engine::asset_id_as_bytes(&profile.id())
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn profile_id(bytes: [u8; 16]) -> AssetId {
    acacia_core::engine::asset_id_from_bytes(bytes)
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
    fn apply(
        zone: &mut Self,
        shape: Self::Shape,
        raw: &Self::Raw,
        profile: Option<Handle<ZoneProfile>>,
    ) -> Result<(), ZoneError>;
    fn bump_rev(revisions: &mut ZoneRevisions, entity: Entity);
    fn falloff(zone: &Self) -> Option<&Curve<f32>>;
    fn set_falloff(zone: &mut Self, falloff: Option<Curve<f32>>) -> Result<(), ZoneError>;
}

/// Write a zone's falloff curve through `out_keys` as C ABI curve keys, its
/// key count to `out_count` and its interpolation and extrapolations to the
/// sampling outputs. A zone that fades linearly has no curve and writes a
/// count of zero.
///
/// # Safety
/// `out_keys` must be valid for `capacity` writable keys when non-null.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
unsafe fn read_falloff<Z: ZoneFfiComponent>(
    entity: FfiEntity,
    out_keys: *mut FfiCurveKey,
    capacity: u32,
    out_count: Out<'_, u32>,
    sampling: [Out<'_, u8>; 3],
) -> StatusCode {
    if out_count.is_null() {
        return report("out_count", ArgError::Null { len: None });
    }
    if sampling.iter().any(Out::is_null) {
        return report("out_interpolation", ArgError::Null { len: None });
    }
    // SAFETY: the caller supplies `capacity` writable keys when non-null; null asks for the count.
    let out = match unsafe { query_out_slice::<FfiCurveKey>(out_keys, capacity) } {
        Ok(out) => out,
        Err(err) => return report("out_keys", err),
    };
    read_zone_with_world::<Z>(entity, Z::MISSING, |_, _, zone| {
        let Some(curve) = Z::falloff(zone) else {
            out_count.write(0);
            return StatusCode::Ok;
        };
        let Ok(count) = u32::try_from(curve.len()) else {
            set_last_error("zone falloff key count overflows u32");
            return StatusCode::InvalidArgument;
        };
        out_count.write(count);
        let [interpolation, pre_extrapolation, post_extrapolation] = sampling;
        interpolation.write(curve.interpolation() as u8);
        pre_extrapolation.write(curve.pre_extrapolation() as u8);
        post_extrapolation.write(curve.post_extrapolation() as u8);
        if out.len() < curve.len() {
            set_last_error("InsufficientCapacity: insufficient zone falloff key capacity");
            return StatusCode::InvalidArgument;
        }
        write_iter(out, curve.keys().map(|key| scalar_key_to_ffi(&key)));
        StatusCode::Ok
    })
}

/// Set a zone's falloff curve from C ABI curve keys, or clear it when `keys`
/// is empty. The curve must be normalized over `[0, 1]`, the fraction of the
/// blend band it is sampled at.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn write_falloff<Z: ZoneFfiComponent>(entity: FfiEntity, keys: &[FfiCurveKey], sampling: [u8; 3]) -> StatusCode {
    let falloff = if keys.is_empty() {
        None
    } else {
        let [interpolation, pre_extrapolation, post_extrapolation] = sampling;
        match normalized_scalar_curve_from_ffi(keys, interpolation, pre_extrapolation, post_extrapolation) {
            Ok(curve) => Some(curve),
            Err(status) => return status,
        }
    };
    let entity = Entity::from(entity);
    write_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(mut zone) = world.get_component_mut::<Z>(entity) else {
            set_last_error(Z::MISSING);
            return StatusCode::ComponentNotFound;
        };
        match Z::set_falloff(&mut zone, falloff) {
            Ok(()) => StatusCode::Ok,
            Err(error) => zone_error(error),
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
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
        let handle = (current != next_profile).then(|| acacia_zone::engine::load_zone_profile(world, next_profile));
        let Some(mut zone) = world.get_component_mut::<Z>(entity) else {
            set_last_error(Z::MISSING);
            return StatusCode::ComponentNotFound;
        };
        if let Err(error) = Z::apply(&mut zone, shape, &data, handle) {
            return zone_error(error);
        }
        if world.get_resource::<ZoneRevisions>().is_none() {
            world.insert_resource(ZoneRevisions::default());
        }
        if let Some(mut revisions) = world.get_resource_mut::<ZoneRevisions>() {
            Z::bump_rev(&mut revisions, entity);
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
