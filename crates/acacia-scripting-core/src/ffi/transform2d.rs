//! FFI for 2D transform components. Parallels `ffi/transform3d.rs`.
//!
//! All rotation values are in **radians** in both Rust and C#.

use acacia_core::engine::{ToGlam, ToScript};
pub mod local;
pub mod world;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ecs::transform2d::{Transform2D, WorldTransform2D};
use acacia_script_fields::node_guard::DIMENSION_2D;
use glam::Vec2;

use crate::ffi::transform_shared::TransformOverlayOps;
use crate::script_commands::{self, CoreCommand, PendingTransform2D};
use crate::types::{FfiTransform2D, FfiVec2};

fn ffi_vec2(v: Vec2) -> FfiVec2 {
    FfiVec2 { x: v.x, y: v.y }
}

fn vec2_from_ffi(v: FfiVec2) -> Vec2 {
    Vec2::new(v.x, v.y)
}

struct Transform2dOps;

impl TransformOverlayOps for Transform2dOps {
    type Local = Transform2D;
    type Global = WorldTransform2D;
    type Pending = PendingTransform2D;
    type FfiTransform = FfiTransform2D;

    const MISSING_LOCAL: &'static str = "entity has no Transform2D";
    const MISSING_GLOBAL: &'static str = "entity has no WorldTransform2D";
    const DIMENSION: u8 = DIMENSION_2D;

    fn changed(world: &World, entity: Entity) -> bool {
        acacia_ecs::engine::transform_2d_changed(world, entity)
    }

    fn overlay_or_parent_empty() -> bool {
        script_commands::transform_2d_or_parent_overlay_is_empty()
    }

    fn overlay_get(entity: Entity) -> Option<Self::Pending> {
        script_commands::overlay_get_2d(entity)
    }

    fn apply_pending(local: &mut Transform2D, pending: &PendingTransform2D) {
        if let Some(p) = pending.position {
            local.set_local_position(p.to_script());
        }
        if let Some(r) = pending.rotation {
            local.set_local_rotation(r);
        }
        if let Some(s) = pending.scale {
            local.set_local_scale(s.to_script());
        }
    }

    fn global_identity() -> WorldTransform2D {
        WorldTransform2D::identity()
    }

    fn combine_global_local(parent: &WorldTransform2D, local: &Transform2D) -> WorldTransform2D {
        parent.combined_with_local(local)
    }

    fn local_identity() -> Transform2D {
        Transform2D::identity()
    }

    fn local_to_ffi(local: Transform2D) -> FfiTransform2D {
        FfiTransform2D {
            position: ffi_vec2(local.local_position().to_glam()),
            rotation: local.local_rotation(),
            scale: ffi_vec2(local.local_scale().to_glam()),
        }
    }

    fn global_to_ffi(global: WorldTransform2D) -> FfiTransform2D {
        FfiTransform2D {
            position: ffi_vec2(global.position().to_glam()),
            rotation: global.rotation(),
            scale: ffi_vec2(global.scale().to_glam()),
        }
    }

    fn local_from_ffi(ffi: FfiTransform2D) -> Transform2D {
        Transform2D::identity()
            .with_local_position(vec2_from_ffi(ffi.position).to_script())
            .with_local_rotation(ffi.rotation)
            .with_local_scale(vec2_from_ffi(ffi.scale).to_script())
    }

    fn overlay_record_transform(entity: Entity, ffi: FfiTransform2D) {
        script_commands::overlay_record_transform_2d(entity, ffi);
    }

    fn set_transform_command(entity: Entity, ffi: FfiTransform2D) -> CoreCommand {
        CoreCommand::SetTransform2D { entity, transform: ffi }
    }
}

#[cfg(test)]
#[path = "../tests/ffi/transform2d/mod.rs"]
mod tests;
