use acacia_animation3d::root_motion::RootMotionMode;
use acacia_core::{AssetId, Entity};

#[derive(Debug)]
pub enum AnimationCommand {
    SetAnimator3DFloat {
        entity: Entity,
        name: String,
        value: f32,
    },
    SetAnimator3DBool {
        entity: Entity,
        name: String,
        value: bool,
    },
    SetAnimator3DInt {
        entity: Entity,
        name: String,
        value: i32,
    },
    SetAnimator3DTrigger {
        entity: Entity,
        name: String,
    },
    SetAnimator3DVec3 {
        entity: Entity,
        name: String,
        value: [f32; 3],
    },
    SetAnimator3DSpeed {
        entity: Entity,
        speed: f32,
    },
    SetAnimator3DEnabled {
        entity: Entity,
        enabled: bool,
    },
    SetAnimator3DRootMotionMode {
        entity: Entity,
        mode: RootMotionMode,
    },
    SetAnimator3DGraph {
        entity: Entity,
        graph_id: AssetId,
    },
    PlayMontage {
        entity: Entity,
        montage_id: AssetId,
        speed: f32,
    },
    StopMontage {
        entity: Entity,
        handle: u64,
    },
    MontageJumpToSection {
        entity: Entity,
        handle: u64,
        section: String,
    },
}
