use super::*;
use acacia_animation3d::{MorphTargetData, MorphTargetRef, MorphWeights, ScriptedMorphWeights};
use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_ffi_abi::{Out, out_value};
use acacia_loader::Handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;

fn setup_world() -> World {
    crate::register();
    let mut world = World::new();
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<MorphWeights>("MorphWeights");
    world.register_component::<ScriptedMorphWeights>("ScriptedMorphWeights");
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world
}

include!("cases.rs");
include!("buffers.rs");
include!("refusals.rs");
