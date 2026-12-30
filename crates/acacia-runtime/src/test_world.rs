//! The transient worlds the managed test suites install, built the way a game
//! world is: the packages this runtime enables install into them through the
//! player's own plugin assembly, so each package registers its zone overrides,
//! components and resources as it does in a game. The player is a headless one,
//! which has every plugin of its packages and opens no device.

use acacia_app::{App, MinimalPlugins};
use acacia_ecs::World;
use acacia_script_cs::dispatch::ManagedScriptDispatchPacketFn;
use acacia_scripting_core::error_buffer::set_last_error;

use crate::plugins::base::{add_package_plugins_before_gpu, add_world_plugins};
use crate::plugins::{add_platform_plugins_for_config, add_platform_plugins_from_gpu};
use crate::{PlayerGraphics, PlayerOutput, RuntimeConfig};

/// The config of a headless player with every package this runtime enables but
/// those `left_out` names.
fn headless_player_config(left_out: &[&str]) -> RuntimeConfig {
    RuntimeConfig {
        engine_packages: crate::package_ffi::enabled_packages()
            .into_iter()
            .filter(|package| !left_out.contains(&package.as_str()))
            .collect(),
        output: PlayerOutput::Headless,
        ..RuntimeConfig::default()
    }
}

/// The packages' install into a headless player's world. The scripting host is
/// the managed test process itself.
///
/// The tween package stays out: its install fixes the capacity for the life
/// of the world, and the managed tween suites choose a capacity per test, so
/// they initialize the runtime themselves.
fn install_packages(app: &mut App) {
    let config = headless_player_config(&["acacia-tweening"]);
    app.add_plugins(MinimalPlugins);
    add_world_plugins(app);
    add_package_plugins_before_gpu(app, &config);
    add_platform_plugins_from_gpu(app, &config, PlayerGraphics::default());
}

/// Build a script harness world as a headless player's world is built, every
/// package this runtime enables installed with the scripting host's plugins,
/// whose managed callbacks go to `dispatch_packet`; bind it as this thread's
/// script world and return its handle. Returns zero with the last error set
/// when `dispatch_packet` is null or a world is already bound on this thread.
///
/// # Safety
///
/// A non-null `dispatch_packet` must be the managed packet dispatch entry,
/// callable on this thread until the harness is uninstalled, and must not
/// unwind.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_harness_install(dispatch_packet: Option<ManagedScriptDispatchPacketFn>) -> u64 {
    acacia_ffi_abi::guard(|| {
        let config = headless_player_config(&[]);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        add_platform_plugins_for_config(&mut app, &config, PlayerGraphics::default());
        // SAFETY: the caller's contract is this function's own.
        unsafe { acacia_script_cs::ffi::script::install_script_harness(app, dispatch_packet) }
    })
}

/// Add to `node` in the script harness `handle` the engine component managed
/// component `kind` names, at its defaults, as the editor's Add Component
/// does. Editor-only: a build has it only with `authoring`, so the test
/// library an install ships has no such export.
#[cfg(feature = "authoring")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_harness_add_component(
    handle: u64,
    node: acacia_scripting_core::FfiEntity,
    kind: u32,
) -> acacia_scripting_core::StatusCode {
    acacia_ffi_abi::guard(|| acacia_script_cs::ffi::script::add_script_harness_component(handle, node, kind))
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

/// Drain every dropped GPU, readback, compute and runtime-mesh handle queued
/// on the world installed on this thread, running the same release systems a
/// frame tick runs (`TextureRelease`, `ComputeRelease`, `ReadbackRelease` and
/// `RuntimeMeshRelease`). Returns `NotReady` without an installed world.
#[cfg(feature = "acacia-rendering")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_world_drain_dropped_handles() -> acacia_scripting_core::StatusCode {
    use acacia_ecs::{IntoSystem, System};
    use acacia_scripting_core::StatusCode;
    acacia_ffi_abi::guard(|| {
        let drained = acacia_scripting_core::ffi::access::write_world(|world| {
            let mut textures = acacia_gpu::plugin::drain_dropped_textures_system.into_system();
            textures.initialize(world);
            textures.run(world);
            #[cfg(feature = "acacia-compute")]
            {
                let mut compute = acacia_gpu::plugin::drain_dropped_compute_objects_system.into_system();
                compute.initialize(world);
                compute.run(world);
            }
            acacia_render::engine::drain_dropped_readbacks_system(world);
            #[cfg(feature = "acacia-rendering3d")]
            acacia_render3d::engine::drain_dropped_runtime_meshes(world);
        });
        if drained.is_some() {
            StatusCode::Ok
        } else {
            set_last_error("no test world is installed on this thread");
            StatusCode::NotReady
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

/// Load `bytes`, a zone profile document as the asset pipeline bakes an
/// authored one, into the asset server of the world this thread pinned, as
/// [`load_document`] does.
///
/// # Safety
///
/// `bytes` must point to `len` readable bytes.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_test_world_load_zone_profile(
    bytes: *const u8,
    len: i32,
    out_id: acacia_ffi_abi::IdOut<'_>,
) -> bool {
    // SAFETY: the caller upholds this function's contract, which `load_document` shares.
    unsafe { load_document::<acacia_zone::ZoneProfile>(bytes, len, out_id) }
}

/// Load `bytes`, a float curve document as the asset pipeline bakes an
/// authored one, into the asset server of the world this thread pinned, as
/// [`load_document`] does.
///
/// # Safety
///
/// `bytes` must point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_test_world_load_float_curve(
    bytes: *const u8,
    len: i32,
    out_id: acacia_ffi_abi::IdOut<'_>,
) -> bool {
    // SAFETY: the caller upholds this function's contract, which `load_document` shares.
    unsafe { load_document::<acacia_curve::FloatCurve>(bytes, len, out_id) }
}

/// Load `bytes`, a document of the asset type `T`, into the asset server of
/// the world this thread pinned. The asset gets a new id that the catalog
/// lists as a `T`, so managed references to it resolve; the id is written,
/// big-endian, to `out_id`. Returns `false` with the last error set when the
/// document does not load.
///
/// # Safety
///
/// `bytes` must point to `len` readable bytes.
unsafe fn load_document<T: acacia_core::Asset>(bytes: *const u8, len: i32, out_id: acacia_ffi_abi::IdOut<'_>) -> bool {
    use acacia_core::{AssetId, AssetState};
    use acacia_loader::catalog::TOML_CATALOG_SCHEMA;
    use acacia_loader::{AssetServer, TomlCatalog};

    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller guarantees the document's bytes.
        let bytes = match unsafe { acacia_ffi_abi::slice(bytes, len) } {
            Ok(bytes) => bytes,
            Err(err) => {
                acacia_scripting_core::report("bytes", err);
                return false;
            }
        };
        if out_id.is_null() {
            set_last_error("out_id is null");
            return false;
        }
        let id = AssetId::new();
        let catalog = format!(
            "schema = {TOML_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = \"group.bin\"\ncompression = \"none\"\n\
             [[entries]]\nasset_id = \"{id}\"\ntype_name = \"{}\"\n\
             content_group = 1\noffset = 0\ncompressed_size = 0\nuncompressed_size = 0\n\
             keys = [\"project://assets/{id}.acaciadata\"]\n",
            T::TYPE_NAME
        );
        let loaded = acacia_scripting_core::ffi::access::write_world(|world| {
            let mut server = world.get_resource_mut::<AssetServer>()?;
            server.add_catalog(TomlCatalog::from_toml(&catalog).expect("fixture catalog"));
            let handle = server.load_from_bytes::<T>(id, bytes);
            if let Some(error) = acacia_loader::engine::handle_error(&handle) {
                set_last_error(&error.to_string());
            }
            Some(handle.state() == AssetState::Loaded)
        });
        match loaded.flatten() {
            Some(true) => {
                out_id.write(*id.value().as_bytes());
                true
            }
            Some(false) => false,
            None => {
                set_last_error("no test world with an asset server is installed on this thread");
                false
            }
        }
    })
}
