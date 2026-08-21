use acacia_core::{ComponentTypeId, Entity};
use glam::{Quat, Vec3};

use crate::script_host::{GCHandle, ScriptTypeId};
use crate::types::*;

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

// --- Vec3 ---

impl From<Vec3> for FfiVec3 {
    fn from(v: Vec3) -> Self {
        FfiVec3 {
            x: v.x,
            y: v.y,
            z: v.z,
        }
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
impl From<acacia_ecs::transform3d::LocalTransform3D> for FfiTransform3D {
    fn from(t: acacia_ecs::transform3d::LocalTransform3D) -> Self {
        FfiTransform3D {
            position: t.position.into(),
            rotation: t.rotation.into(),
            scale: t.scale.into(),
        }
    }
}

#[cfg(feature = "dimension-3d")]
impl From<FfiTransform3D> for acacia_ecs::transform3d::LocalTransform3D {
    fn from(t: FfiTransform3D) -> Self {
        acacia_ecs::transform3d::LocalTransform3D {
            position: t.position.into(),
            rotation: t.rotation.into(),
            scale: t.scale.into(),
        }
    }
}

// --- ComponentTypeId ---

impl From<ComponentTypeId> for FfiComponentTypeId {
    fn from(id: ComponentTypeId) -> Self {
        FfiComponentTypeId(id.0)
    }
}

impl From<FfiComponentTypeId> for ComponentTypeId {
    fn from(id: FfiComponentTypeId) -> Self {
        ComponentTypeId(id.0)
    }
}

// --- ScriptTypeId ---

impl From<ScriptTypeId> for FfiScriptTypeId {
    fn from(id: ScriptTypeId) -> Self {
        FfiScriptTypeId(id.0)
    }
}

impl From<FfiScriptTypeId> for ScriptTypeId {
    fn from(id: FfiScriptTypeId) -> Self {
        ScriptTypeId(id.0)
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

// --- BVec3 ---

impl From<glam::BVec3> for FfiBVec3 {
    fn from(v: glam::BVec3) -> Self {
        FfiBVec3 {
            x: v.x as u8,
            y: v.y as u8,
            z: v.z as u8,
        }
    }
}

impl From<FfiBVec3> for glam::BVec3 {
    fn from(v: FfiBVec3) -> Self {
        glam::BVec3::new(v.x != 0, v.y != 0, v.z != 0)
    }
}

#[cfg(test)]
#[path = "tests/conversions/mod.rs"]
mod tests;
