use acacia_core::engine::{
    TextureRefParts, asset_id_as_bytes, asset_id_from_bytes, texture_ref_from_parts, texture_ref_parts,
};
use acacia_core::{AssetId, ComponentTypeId, Entity, TextureRef};
use acacia_ffi_abi::In;
use glam::{Quat, Vec2, Vec3};

use crate::error_buffer::report;
use crate::ffi::validation::invalid_arg;
use crate::status::StatusCode;
use crate::types::*;
use {crate::script_host::ScriptTypeId, acacia_script_fields::reference_table::GCHandle};

// --- Entity ---

impl From<Entity> for FfiEntity {
    fn from(e: Entity) -> Self {
        // Entity stores (generation << 32 | index) as a single u64.
        // We preserve the same bit layout.
        let bits = (e.generation() as u64) << 32 | e.index() as u64;
        FfiEntity(bits)
    }
}

impl From<FfiEntity> for Entity {
    fn from(e: FfiEntity) -> Self {
        let index = e.0 as u32;
        let generation = (e.0 >> 32) as u32;
        Entity::new(index, generation)
    }
}

// --- Vec2 ---

impl From<Vec2> for FfiVec2 {
    fn from(v: Vec2) -> Self {
        FfiVec2 { x: v.x, y: v.y }
    }
}

impl From<FfiVec2> for Vec2 {
    fn from(v: FfiVec2) -> Self {
        Vec2::new(v.x, v.y)
    }
}

// --- Vec3 ---

impl From<Vec3> for FfiVec3 {
    fn from(v: Vec3) -> Self {
        FfiVec3 { x: v.x, y: v.y, z: v.z }
    }
}

impl From<FfiVec3> for Vec3 {
    fn from(v: FfiVec3) -> Self {
        Vec3::new(v.x, v.y, v.z)
    }
}

// --- Quat ---

impl From<Quat> for FfiQuat {
    fn from(q: Quat) -> Self {
        FfiQuat {
            x: q.x,
            y: q.y,
            z: q.z,
            w: q.w,
        }
    }
}

impl From<FfiQuat> for Quat {
    fn from(q: FfiQuat) -> Self {
        Quat::from_xyzw(q.x, q.y, q.z, q.w)
    }
}

// --- Transform ---

#[cfg(feature = "dimension-3d")]
impl From<acacia_ecs::transform3d::Transform3D> for FfiTransform3D {
    fn from(t: acacia_ecs::transform3d::Transform3D) -> Self {
        FfiTransform3D {
            position: t.local_position().into(),
            rotation: t.local_rotation().into(),
            scale: t.local_scale().into(),
        }
    }
}

#[cfg(feature = "dimension-3d")]
impl From<FfiTransform3D> for acacia_ecs::transform3d::Transform3D {
    fn from(t: FfiTransform3D) -> Self {
        acacia_ecs::transform3d::Transform3D::identity()
            .with_local_position(t.position.into())
            .with_local_rotation(t.rotation.into())
            .with_local_scale(t.scale.into())
    }
}

// --- ComponentTypeId ---

impl From<ComponentTypeId> for FfiComponentTypeId {
    fn from(id: ComponentTypeId) -> Self {
        FfiComponentTypeId(id.value())
    }
}

impl From<FfiComponentTypeId> for ComponentTypeId {
    fn from(id: FfiComponentTypeId) -> Self {
        ComponentTypeId::from_raw_unchecked(id.0)
    }
}

// --- ScriptTypeId ---

impl From<ScriptTypeId> for FfiScriptTypeId {
    fn from(id: ScriptTypeId) -> Self {
        FfiScriptTypeId(id.value())
    }
}

impl From<FfiScriptTypeId> for ScriptTypeId {
    fn from(id: FfiScriptTypeId) -> Self {
        ScriptTypeId::from_raw_unchecked(id.0)
    }
}

// --- GCHandle ---

impl From<GCHandle> for FfiGCHandle {
    fn from(h: GCHandle) -> Self {
        FfiGCHandle(h.0)
    }
}

impl From<FfiGCHandle> for GCHandle {
    fn from(h: FfiGCHandle) -> Self {
        GCHandle(h.0)
    }
}

// --- TextureRef ---

// The `kind` byte of each `TextureRef` form in a `FfiTextureRef`, the values
// of C# `TextureKind` with 0 for the empty reference.
const TEXTURE_KIND_EMPTY: u8 = 0;
const TEXTURE_KIND_ASSET: u8 = 1;
const TEXTURE_KIND_RENDER_ASSET: u8 = 2;
const TEXTURE_KIND_RUNTIME: u8 = 3;
const TEXTURE_KIND_RENDER: u8 = 4;

impl From<TextureRef> for FfiTextureRef {
    fn from(texture: TextureRef) -> Self {
        let (kind, handle, asset_id) = match texture_ref_parts(texture) {
            TextureRefParts::Nil => (TEXTURE_KIND_EMPTY, 0, AssetId::NIL),
            TextureRefParts::Asset(id) => (TEXTURE_KIND_ASSET, 0, id),
            TextureRefParts::RenderAsset(id) => (TEXTURE_KIND_RENDER_ASSET, 0, id),
            TextureRefParts::Runtime(bits) => (TEXTURE_KIND_RUNTIME, bits, AssetId::NIL),
            TextureRefParts::Render(bits) => (TEXTURE_KIND_RENDER, bits, AssetId::NIL),
        };
        FfiTextureRef {
            kind,
            _pad: [0; 7],
            handle,
            asset_id: *asset_id_as_bytes(&asset_id),
        }
    }
}

/// Decode the texture reference a script passed as `arg`.
///
/// The bytes come from a script, so every field a kind does not use must be
/// zero: an asset kind carries a non-nil id and no handle, a runtime or
/// render kind a non-zero handle and a nil id, and the empty kind neither.
/// Anything else, an unknown kind among it, records the reason and fails
/// with [`StatusCode::InvalidArgument`]. Whether the texture exists is the
/// host consumer's check, when it resolves the reference.
pub fn texture_ref(arg: &'static str, value: In<'_, FfiTextureRef>) -> Result<TextureRef, StatusCode> {
    let value = acacia_ffi_abi::required(value).map_err(|err| report(arg, err))?;
    let id = asset_id_from_bytes(value.asset_id);
    let parts = match value.kind {
        TEXTURE_KIND_EMPTY if value.handle == 0 && id == AssetId::NIL => TextureRefParts::Nil,
        TEXTURE_KIND_EMPTY => return invalid_arg(&format!("{arg}: an empty texture carries no handle or id")),
        TEXTURE_KIND_ASSET | TEXTURE_KIND_RENDER_ASSET if value.handle != 0 => {
            return invalid_arg(&format!("{arg}: a texture asset carries no handle"));
        }
        TEXTURE_KIND_ASSET | TEXTURE_KIND_RENDER_ASSET if id == AssetId::NIL => {
            return invalid_arg(&format!("{arg}: a texture asset needs a non-nil id"));
        }
        TEXTURE_KIND_ASSET => TextureRefParts::Asset(id),
        TEXTURE_KIND_RENDER_ASSET => TextureRefParts::RenderAsset(id),
        TEXTURE_KIND_RUNTIME | TEXTURE_KIND_RENDER if value.handle == 0 => {
            return invalid_arg(&format!("{arg}: a runtime or render texture needs a non-zero handle"));
        }
        TEXTURE_KIND_RUNTIME | TEXTURE_KIND_RENDER if id != AssetId::NIL => {
            return invalid_arg(&format!("{arg}: a runtime or render texture carries no asset id"));
        }
        TEXTURE_KIND_RUNTIME => TextureRefParts::Runtime(value.handle),
        TEXTURE_KIND_RENDER => TextureRefParts::Render(value.handle),
        kind => return invalid_arg(&format!("{arg}: {kind} is not a texture kind")),
    };
    Ok(texture_ref_from_parts(parts))
}

#[cfg(test)]
#[path = "tests/conversions/mod.rs"]
mod tests;
