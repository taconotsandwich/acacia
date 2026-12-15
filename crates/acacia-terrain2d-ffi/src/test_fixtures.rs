use acacia_core::Entity;
use acacia_scripting_core::ffi::world_ptr::with_world_mut;
use acacia_scripting_core::{StatusCode, types::FfiEntity};
use acacia_terrain::terrain2d::Terrain2D;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_test_world_attach(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let entity = Entity::from(entity);
        with_world_mut(|world| {
            if !world.is_alive(entity) {
                return StatusCode::EntityDead;
            }
            world.register_component::<Terrain2D>("Terrain2D");
            if world.get_component::<Terrain2D>(entity).is_some() {
                return StatusCode::AlreadyExists;
            }
            world.add_component(entity, Terrain2D::default());
            StatusCode::Ok
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
