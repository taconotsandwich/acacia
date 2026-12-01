//! FFI for 2D transform components. Parallels `ffi/transform3d.rs`.
//!
//! All rotation values cross the FFI in **radians**. C# wrappers convert to
//! degrees on the managed side per the pinned 2D conventions.

use acacia_core::Entity;
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_script_fields::node_guard::DIMENSION_2D;
use glam::Vec2;

use crate::abi::{In, Out, required};
use crate::error_buffer::report;
use crate::ffi::transform_shared::{
    TransformOverlayOps, get_batch, patch_local, read_global, read_local, set_batch, write_checked_out, write_transform,
};
use crate::script_commands::{self, CoreCommand, PendingTransform2D};
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiTransform2D, FfiVec2};

fn ffi_vec2(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

struct Transform2dOps;

impl TransformOverlayOps for Transform2dOps {
    type Local = LocalTransform2D;
    type Global = GlobalTransform2D;
    type Pending = PendingTransform2D;
    type FfiTransform = FfiTransform2D;

    const MISSING_LOCAL: &'static str = "entity has no LocalTransform2D";
    const MISSING_GLOBAL: &'static str = "entity has no GlobalTransform2D";
    const DIMENSION: u8 = DIMENSION_2D;

    fn overlay_or_parent_empty() -> bool {
        script_commands::transform_2d_or_parent_overlay_is_empty()
    }

    fn overlay_get(entity: Entity) -> Option<Self::Pending> {
        script_commands::overlay_get_2d(entity)
    }

    fn apply_pending(local: &mut LocalTransform2D, pending: &PendingTransform2D) {
        if let Some(p) = pending.position {
            local.position = p;
        }
        if let Some(r) = pending.rotation {
            local.rotation = r;
        }
        if let Some(s) = pending.scale {
            local.scale = s;
        }
    }

    fn global_identity() -> GlobalTransform2D {
        GlobalTransform2D::identity()
    }

    fn combine_global_local(parent: &GlobalTransform2D, local: &LocalTransform2D) -> GlobalTransform2D {
        parent.combined_with_local(local)
    }

    fn local_identity() -> LocalTransform2D {
        LocalTransform2D::identity()
    }

    fn local_to_ffi(local: LocalTransform2D) -> FfiTransform2D {
        FfiTransform2D {
            position: ffi_vec2(local.position),
            rotation: local.rotation,
            scale: ffi_vec2(local.scale),
        }
    }

    fn global_to_ffi(global: GlobalTransform2D) -> FfiTransform2D {
        FfiTransform2D {
            position: ffi_vec2(global.position),
            rotation: global.rotation,
            scale: ffi_vec2(global.scale),
        }
    }

    fn local_from_ffi(ffi: FfiTransform2D) -> LocalTransform2D {
        LocalTransform2D {
            position: vec2_from_ffi(ffi.position),
            rotation: ffi.rotation,
            scale: vec2_from_ffi(ffi.scale),
        }
    }

    fn overlay_record_transform(entity: Entity, ffi: FfiTransform2D) {
        script_commands::overlay_record_transform_2d(entity, ffi);
    }

    fn set_transform_command(entity: Entity, ffi: FfiTransform2D) -> CoreCommand {
        CoreCommand::SetTransform2D { entity, transform: ffi }
    }
}

include!("transform_2d/local.rs");
include!("transform_2d/global.rs");

#[cfg(test)]
#[path = "../tests/ffi/transform_2d/mod.rs"]
mod tests;
