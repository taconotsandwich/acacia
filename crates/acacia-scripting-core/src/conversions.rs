use acacia_core::{ComponentTypeId, Entity};
use glam::{Quat, Vec2, Vec3};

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

#[cfg(test)]
#[path = "tests/conversions/mod.rs"]
mod tests;
