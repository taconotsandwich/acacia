use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use acacia_app::App;

#[cfg(not(target_arch = "wasm32"))]
use super::ManagedCoreClrRuntimeResource;

pub(crate) struct ManagedWebRuntimeResource;

impl acacia_ecs::Resource for ManagedWebRuntimeResource {}

static MANAGED_PLAY_STARTS_PREVIOUSLY_BLOCKED: AtomicBool = AtomicBool::new(false);
static NEXT_MANAGED_PLAY_OWNER: AtomicU64 = AtomicU64::new(1);
static ACTIVE_MANAGED_PLAY_OWNER: AtomicU64 = AtomicU64::new(0);

pub(crate) struct ManagedPlaySessionOwner(pub(crate) u64);

impl acacia_ecs::Resource for ManagedPlaySessionOwner {}

struct PackagedManagedPlayShutdownRegistered;

impl acacia_ecs::Resource for PackagedManagedPlayShutdownRegistered {}

pub(crate) fn begin_managed_play_session() -> Result<u64, String> {
    #[cfg(feature = "acacia-networking")]
    let result = acacia_net::ffi::begin_managed_play_session();
    #[cfg(not(feature = "acacia-networking"))]
    let result = acacia_scripting_core::dispatch::try_begin_managed_play_and_block_service_starts()
        .ok_or_else(|| "a managed play generation is already active".to_string());
    let previously_blocked = result?;
    MANAGED_PLAY_STARTS_PREVIOUSLY_BLOCKED.store(previously_blocked, Ordering::SeqCst);
    let owner = loop {
        let candidate = NEXT_MANAGED_PLAY_OWNER.fetch_add(1, Ordering::SeqCst);
        if candidate != 0 {
            break candidate;
        }
    };
    if ACTIVE_MANAGED_PLAY_OWNER
        .compare_exchange(0, owner, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        acacia_scripting_core::dispatch::cancel_managed_play_start(previously_blocked);
        return Err("managed play owner state is already claimed".to_string());
    }
    Ok(owner)
}

pub(crate) fn activate_managed_play_generation(
    scope: &mut acacia_script_cs::ffi::world_ptr::WorldScope,
) -> Result<(), String> {
    invoke_managed_play_begin_generation(scope)?;
    acacia_scripting_core::dispatch::allow_managed_play_service_starts();
    Ok(())
}

pub(crate) fn register_packaged_managed_play_shutdown(app: &mut App) {
    if app
        .world
        .get_resource::<PackagedManagedPlayShutdownRegistered>()
        .is_some()
    {
        return;
    }
    app.world
        .insert_resource(PackagedManagedPlayShutdownRegistered);
    app.add_shutdown_hook("managed-play", |world| {
        if world.get_resource::<ManagedPlaySessionOwner>().is_none() {
            return Ok(());
        }
        super::teardown_managed_play(world).map(|_| ())
    });
}

pub(crate) fn cancel_managed_play_session_start(world: &mut acacia_ecs::World, owner: u64) {
    world.remove_resource::<ManagedPlaySessionOwner>();
    let _ =
        ACTIVE_MANAGED_PLAY_OWNER.compare_exchange(owner, 0, Ordering::SeqCst, Ordering::SeqCst);
    let previously_blocked = MANAGED_PLAY_STARTS_PREVIOUSLY_BLOCKED.swap(false, Ordering::SeqCst);
    acacia_scripting_core::dispatch::cancel_managed_play_start(previously_blocked);
}

pub(in crate::managed_scripts) fn validate_managed_play_owner(
    world: &acacia_ecs::World,
    operation: &str,
) -> Result<u64, String> {
    let owner = world
        .get_resource::<ManagedPlaySessionOwner>()
        .ok_or_else(|| "world does not own a managed play session".to_string())?
        .0;
    if ACTIVE_MANAGED_PLAY_OWNER.load(Ordering::SeqCst) != owner {
        return Err("world owns a stale managed play session".to_string());
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(runtime) = world.get_resource::<ManagedCoreClrRuntimeResource>() {
        runtime.validate_play_owner(operation)?;
    }
    Ok(owner)
}

pub(super) fn finish_managed_play_shutdown(world: &mut acacia_ecs::World) -> Result<(), String> {
    let owner = validate_managed_play_owner(world, "finish managed play shutdown")?;
    ACTIVE_MANAGED_PLAY_OWNER
        .compare_exchange(owner, 0, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| "managed play owner changed during shutdown".to_string())?;
    world.remove_resource::<ManagedPlaySessionOwner>();
    MANAGED_PLAY_STARTS_PREVIOUSLY_BLOCKED.store(false, Ordering::SeqCst);
    #[cfg(feature = "acacia-networking")]
    acacia_net::ffi::finish_managed_play_session();
    #[cfg(not(feature = "acacia-networking"))]
    acacia_scripting_core::dispatch::finish_managed_play();
    Ok(())
}

#[cfg(test)]
pub(super) fn reset_managed_play_for_tests() {
    ACTIVE_MANAGED_PLAY_OWNER.store(0, Ordering::SeqCst);
    MANAGED_PLAY_STARTS_PREVIOUSLY_BLOCKED.store(false, Ordering::SeqCst);
    #[cfg(feature = "acacia-networking")]
    acacia_net::ffi::finish_managed_play_session();
    #[cfg(not(feature = "acacia-networking"))]
    acacia_scripting_core::dispatch::finish_managed_play();
    acacia_scripting_core::dispatch::allow_managed_play_service_starts();
}

pub(super) fn begin_managed_play_shutdown(world: &mut acacia_ecs::World) -> Result<(), String> {
    validate_managed_play_owner(world, "begin managed play shutdown")?;
    acacia_scripting_core::dispatch::block_managed_play_service_starts();
    invoke_managed_play_begin_exit(world)
}

pub(super) fn invoke_managed_play_exit(world: &mut acacia_ecs::World) -> Result<(), String> {
    let exit = world
        .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
        .map(|play| play.exit)
        .ok_or_else(|| "managed play session has no administrative dispatcher".to_string())?;
    let status = invoke_managed_play_administration(world, exit)?;
    if status == 0 {
        Ok(())
    } else {
        Err(format!(
            "managed administrative play exit failed with code {status}"
        ))
    }
}

fn invoke_managed_play_begin_exit(world: &mut acacia_ecs::World) -> Result<(), String> {
    let begin_exit = world
        .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
        .map(|play| play.begin_exit)
        .ok_or_else(|| "managed play session has no administrative dispatcher".to_string())?;
    let status = invoke_managed_play_administration(world, begin_exit)?;
    if status == 0 {
        Ok(())
    } else {
        Err(format!(
            "managed administrative play begin-exit failed with code {status}"
        ))
    }
}

pub(super) fn invoke_managed_play_administration(
    world: &mut acacia_ecs::World,
    callback: unsafe extern "C" fn() -> i32,
) -> Result<i32, String> {
    acacia_script_cs::ffi::world_ptr::enter_world(world, |_| {
        // SAFETY: `callback` is an argument-free administrative entry point
        // the managed play dispatcher resolved, and the world it may re-enter
        // is bound with no host borrow live.
        unsafe { callback() }
    })
    .ok_or_else(|| "managed play administration could not enter the world context".to_string())
}

fn invoke_managed_play_begin_generation(
    scope: &mut acacia_script_cs::ffi::world_ptr::WorldScope,
) -> Result<(), String> {
    let begin_generation = scope
        .with_mut(|world| {
            world
                .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
                .map(|play| play.begin_generation)
        })
        .ok_or_else(|| "managed play session has no administrative dispatcher".to_string())?;
    // SAFETY: `begin_generation` is an argument-free administrative entry
    // point the managed play dispatcher resolved, and no host lend of the
    // bound world is live while it runs.
    let status = unsafe { begin_generation() };
    if status == 0 {
        Ok(())
    } else {
        Err(format!(
            "managed play begin-generation failed with code {status}"
        ))
    }
}

pub(super) fn stop_native_play_services(_world: &mut acacia_ecs::World) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut errors: Vec<String> = Vec::new();
    #[cfg(feature = "acacia-networking")]
    if let Some(net) = _world.get_resource::<acacia_net::NetworkSession>()
        && let Err(error) = net.stop_and_wait(std::time::Duration::from_secs(5))
    {
        errors.push(format!(
            "failed to stop managed play network session: {error}"
        ));
    }
    #[cfg(feature = "acacia-networking")]
    if let Err(error) =
        acacia_net::ffi::stop_and_destroy_all_standalone_sessions(std::time::Duration::from_secs(5))
    {
        errors.push(format!(
            "failed to stop standalone managed play network session: {error}"
        ));
    }
    #[cfg(feature = "internal-server-http")]
    if let Some(server) = _world.get_resource::<acacia_http::HttpServer>() {
        if let Err(error) = server.stop() {
            errors.push(format!("failed to stop managed play HTTP server: {error}"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

pub(super) fn reset_native_play_administrative_state() -> Result<(), String> {
    #[cfg(feature = "acacia-persistence")]
    acacia_script_cs::ffi::persistence::reset_administrative_state()?;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn shutdown_managed_play_runtime(world: &mut acacia_ecs::World) -> Result<(), String> {
    if world
        .get_resource::<super::super::nativeaot::ManagedNativeRuntimeResource>()
        .is_some()
        || world.get_resource::<ManagedWebRuntimeResource>().is_some()
    {
        return Ok(());
    }
    let (host, engine_dll, unload_gameplay_assembly) = {
        let runtime = world
            .get_resource::<ManagedCoreClrRuntimeResource>()
            .ok_or_else(|| "no CoreCLR managed play runtime is loaded".to_string())?;
        runtime.validate_play_owner("shut down managed play runtime")?;
        (
            runtime.host,
            runtime.engine_dll.clone(),
            runtime.unload_gameplay_assembly,
        )
    };
    if unload_gameplay_assembly {
        host.shutdown_gameplay_assembly(&engine_dll)
            .map_err(|error| format!("managed gameplay assembly shutdown failed: {error}"))?;
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn shutdown_managed_play_runtime(world: &mut acacia_ecs::World) -> Result<(), String> {
    if world.get_resource::<ManagedWebRuntimeResource>().is_some() {
        Ok(())
    } else {
        Err("no browser managed play runtime is loaded".to_string())
    }
}

pub(super) fn remove_managed_play_resources(world: &mut acacia_ecs::World) {
    if let Some(script_types) = world.get_resource_mut::<acacia_scripting_core::ScriptTypeMap>() {
        script_types.abort_registration_set();
    }
    if let Some(lifecycle) =
        world.get_resource_mut::<acacia_scripting_core::ManagedLifecycleRegistry>()
    {
        lifecycle.abort_registration_set();
    }
    world.insert_resource(acacia_script_cs::ScriptDispatcher::new());
    world.remove_resource::<acacia_script_cs::data_dispatch::DataDispatcher>();
    world.remove_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>();
    world.remove_resource::<acacia_script_cs::systems::ScriptDispatchIndex>();
    #[cfg(not(target_arch = "wasm32"))]
    world.remove_resource::<ManagedCoreClrRuntimeResource>();
    #[cfg(not(target_arch = "wasm32"))]
    world.remove_resource::<super::super::nativeaot::ManagedNativeRuntimeResource>();
    world.remove_resource::<ManagedWebRuntimeResource>();
}
