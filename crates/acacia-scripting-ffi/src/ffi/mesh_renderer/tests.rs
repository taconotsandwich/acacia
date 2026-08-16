use super::*;

#[cfg(test)]
mod cases {
    #[cfg(feature = "acacia-animation3d")]
    use acacia_animation3d::{MorphTargetData, MorphTargetRef, MorphWeights};
    #[cfg(feature = "acacia-animation3d")]
    use acacia_core::AssetId;
    use acacia_ecs::world::World;
    #[cfg(feature = "acacia-animation3d")]
    use acacia_loader::Handle;
    use acacia_render3d::{
        BillboardRenderer, Decal, DecalChannels, MeshFilter3D, MeshRenderer3D,
        SkinnedMeshRenderer3D,
    };

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::{FfiEntity, StatusCode};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<BillboardRenderer>("BillboardRenderer3D");
        world.register_component::<Decal>("Decal3D");
        world.register_component::<MeshFilter3D>("MeshFilter3D");
        world.register_component::<MeshRenderer3D>("MeshRenderer3D");
        #[cfg(feature = "acacia-animation3d")]
        world.register_component::<MorphTargetRef>("MorphTargetRef");
        #[cfg(feature = "acacia-animation3d")]
        world.register_component::<MorphWeights>("MorphWeights");
        world.register_component::<SkinnedMeshRenderer3D>("SkinnedMeshRenderer3D");
        world
    }

    include!("tests/renderers.rs");
    include!("tests/skinning.rs");
    include!("tests/decal_and_errors.rs");
}
