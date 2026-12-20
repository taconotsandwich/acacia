//! The transient worlds the managed test suites install, built the way a game
//! world is: the packages this runtime enables install into them through the
//! player's own plugin assembly, so each package registers its zone overrides,
//! components and resources as it does in a game.

use acacia_app::{App, MinimalPlugins};
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::set_last_error;

use crate::RuntimeConfig;
use crate::plugins::base::{add_package_plugins_before_gpu, add_world_plugins};

/// The packages' install up to the point a game world opens its graphics
/// device, which a test world has none of, plus the package wiring that needs
/// no device. The scripting host is the managed test process itself.
///
/// The tween package stays out: its install fixes the capacity for the life
/// of the world, and the managed tween suites choose a capacity per test, so
/// they initialize the runtime themselves.
fn install_packages(app: &mut App) {
    let config = RuntimeConfig {
        engine_packages: crate::package_ffi::enabled_packages()
            .into_iter()
            .filter(|package| package != "acacia-tweening")
            .collect(),
        ..RuntimeConfig::default()
    };
    app.add_plugins(MinimalPlugins);
    add_world_plugins(app);
    add_package_plugins_before_gpu(app, &config);
    crate::plugins::render::add_post_plugins(app, &config);
}

/// Allocate a fresh `World`, install every enabled package into it, install
/// it on the script thread-local world pointer, and return an opaque handle.
/// Returns zero if a world is already pinned on this thread.
///
/// Intended only for cross-process test fixtures (the C# host-process
/// integration suite). Production callers route through
/// [`acacia_scripting_core::ffi::world_ptr::enter_world`] instead.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_world_install() -> u64 {
    acacia_ffi_abi::guard(|| {
        let mut app = App::new();
        install_packages(&mut app);
        let world = Box::new(std::mem::replace(&mut app.world, World::new()));
        acacia_scripting_core::ffi::world_ptr::install_owned_world(world).unwrap_or_else(|| {
            set_last_error("script world pointer already set");
            0
        })
    })
}

/// Register a bounded byte component in the installed integration-test world.
/// Returns its process-local type ID, or zero on invalid layout/world access.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_world_register_component(size: u32, alignment: u32) -> u32 {
    acacia_ffi_abi::guard(|| {
        use acacia_core::ComponentTypeId;
        if size == 0 || size > 1024 * 1024 || alignment > 64 {
            return 0;
        }
        let Ok(layout) = std::alloc::Layout::from_size_align(size as usize, alignment as usize) else {
            return 0;
        };
        acacia_scripting_core::ffi::access::write_world(|world| {
            let id = ComponentTypeId::next_dynamic();
            world
                .component_registry_mut()
                .register_by_id(id, layout, None, None, "IntegrationTestData");
            u32::try_from(id.value()).unwrap_or(0)
        })
        .unwrap_or(0)
    })
}

/// Assemble the camera renderers of the world installed on this thread, as a
/// player assembles a project's, from a manifest of `quality_levels` quality
/// levels that change nothing. Returns `NotReady` without an installed
/// world, and `InternalError` with the last error set when assembly fails.
#[cfg(feature = "acacia-rendering")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_world_assemble_renderers(quality_levels: u32) -> acacia_scripting_core::StatusCode {
    use acacia_scripting_core::StatusCode;
    acacia_ffi_abi::guard(|| {
        let manifest = acacia_loader::RendererManifest {
            quality_levels: (0..quality_levels)
                .map(|_| acacia_loader::BakedQualityLevel::default())
                .collect(),
            ..acacia_loader::RendererManifest::default()
        };
        let assembled = acacia_scripting_core::ffi::access::write_world(|world| {
            if world.get_resource::<acacia_render::AcaciaRenderer>().is_none() {
                world.insert_resource(acacia_render::AcaciaRenderer::new());
            }
            acacia_render::config::assemble_renderers(world, &manifest)
        });
        match assembled {
            Some(Ok(_)) => StatusCode::Ok,
            Some(Err(error)) => {
                set_last_error(&error.to_string());
                StatusCode::InternalError
            }
            None => {
                set_last_error("no test world is installed on this thread");
                StatusCode::NotReady
            }
        }
    })
}

/// Tear down a world previously installed via [`acacia_test_world_install`] on
/// this thread. Clears the thread-local world pointer and frees the world.
/// Returns `false`, and frees nothing, for any other value: zero, a handle that
/// is not the world this thread pinned, or when no world is pinned.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_world_uninstall(handle: u64) -> bool {
    acacia_ffi_abi::guard(|| acacia_scripting_core::ffi::world_ptr::uninstall_owned_world(handle))
}
