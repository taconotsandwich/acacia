use super::*;

#[cfg(test)]
mod cases {
    #[cfg(feature = "acacia-animation3d")]
    use acacia_animation3d::{MorphTargetData, MorphTargetRef, MorphWeights, ScriptedMorphWeights};
    #[cfg(feature = "acacia-animation3d")]
    use acacia_core::AssetId;
    use acacia_ecs::world::World;
    #[cfg(feature = "acacia-animation3d")]
    use acacia_loader::{Handle, HandleState};
    use acacia_render3d::{
        BillboardRenderer, Decal, DecalChannels, MeshFilter3D, MeshRenderer3D,
        SkinnedMeshRenderer3D,
    };

    use super::*;
    use acacia_scripting_core::abi::{Out, out_value};
    use acacia_scripting_core::error_buffer::peek_last_error;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiEntity, StatusCode};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<BillboardRenderer>("BillboardRenderer");
        world.register_component::<Decal>("Decal");
        world.register_component::<MeshFilter3D>("MeshFilter3D");
        world.register_component::<MeshRenderer3D>("MeshRenderer3D");
        #[cfg(feature = "acacia-animation3d")]
        world.register_component::<MorphTargetRef>("MorphTargetRef");
        #[cfg(feature = "acacia-animation3d")]
        world.register_component::<MorphWeights>("MorphWeights");
        #[cfg(feature = "acacia-animation3d")]
        world.register_component::<ScriptedMorphWeights>("ScriptedMorphWeights");
        world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
        world
    }

    include!("renderers.rs");
    include!("skinning.rs");
    include!("decal_and_errors.rs");
    include!("buffers.rs");
}
