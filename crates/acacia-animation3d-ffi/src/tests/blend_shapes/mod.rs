use super::*;
use acacia_animation3d::{AnimationRuntimePlugin, MorphTargetData, MorphTargetRef, MorphWeights, ScriptedMorphWeights};
use acacia_app::App;
use acacia_core::AssetId;
use acacia_core::AssetState;
use acacia_ffi_abi::{Out, out_value};
use acacia_loader::Handle;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::enter_world;

/// The world `AnimationRuntimePlugin` builds, which keeps the scripted layer
/// beside every morph target reference.
fn setup_world() -> World {
    crate::register();
    let mut app = App::new();
    app.add_plugin(AnimationRuntimePlugin);
    let mut world = app.world;
    world.register_component::<SkinnedMeshRenderer>("SkinnedMeshRenderer");
    world
}

include!("cases.rs");
include!("buffers.rs");
include!("refusals.rs");
