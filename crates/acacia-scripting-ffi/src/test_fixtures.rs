use acacia_app::LaunchValues;
use acacia_ecs::World;
use acacia_scripting_core::FfiBool;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::install_owned_world;

/// Allocates a `World`, holding an empty `LaunchValues` when `with_values` is
/// true and none otherwise, binds it as the calling thread's script world, and
/// returns it as an opaque handle. Returns zero with the last error set when a
/// world is already bound on this thread, so it never reaches a running game.
///
/// For the managed test suite, which frees the world with
/// `acacia_test_world_uninstall`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_launch_values_test_world_install(with_values: FfiBool) -> u64 {
    acacia_ffi_abi::guard(|| {
        let mut world = Box::new(World::new());
        if with_values.into() {
            world.insert_resource(LaunchValues::default());
        }
        install_owned_world(world).unwrap_or_else(|| {
            set_last_error("script world pointer already set");
            0
        })
    })
}

#[cfg(test)]
#[path = "tests/test_fixtures/mod.rs"]
mod tests;
