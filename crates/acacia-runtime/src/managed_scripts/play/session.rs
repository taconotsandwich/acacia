use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use acacia_app::App;

#[cfg(not(target_arch = "wasm32"))]
use super::{ManagedCoreClrRuntimeResource, ManagedScriptRetrySnapshot};

pub(crate) struct ManagedWebRuntimeResource;

impl acacia_ecs::Resource for ManagedWebRuntimeResource {}

static MANAGED_PLAY_STARTS_PREVIOUSLY_BLOCKED: AtomicBool = AtomicBool::new(false);
static NEXT_MANAGED_PLAY_OWNER: AtomicU64 = AtomicU64::new(1);
static ACTIVE_MANAGED_PLAY_OWNER: AtomicU64 = AtomicU64::new(0);

/// The play session a world owns.
pub(crate) struct ManagedPlaySessionOwner {
    pub(super) id: u64,
    /// The scripts a failed setup or reload saved, for the teardown that ends
    /// the live ones to put back. A refused teardown ends none, so they wait
    /// here until one runs.
    #[cfg(not(target_arch = "wasm32"))]
    retry_snapshot: Option<ManagedScriptRetrySnapshot>,
}

impl acacia_ecs::Resource for ManagedPlaySessionOwner {}

impl ManagedPlaySessionOwner {
    pub(crate) fn new(id: u64) -> Self {
        Self {
            id,
            #[cfg(not(target_arch = "wasm32"))]
            retry_snapshot: None,
        }
    }
}

/// Has the next teardown that runs put `snapshot` back once it has ended the
/// live scripts.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn hold_retry_snapshot(world: &mut acacia_ecs::World, snapshot: &ManagedScriptRetrySnapshot) {
    if let Some(mut session) = world.get_resource_mut::<ManagedPlaySessionOwner>() {
        session.retry_snapshot = Some(snapshot.clone());
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn held_retry_snapshot(world: &acacia_ecs::World) -> Option<ManagedScriptRetrySnapshot> {
    world.get_resource::<ManagedPlaySessionOwner>()?.retry_snapshot.clone()
}

struct PackagedManagedPlayShutdownRegistered;

impl acacia_ecs::Resource for PackagedManagedPlayShutdownRegistered {}

pub(crate) fn begin_managed_play_session() -> Result<u64, String> {
    let previously_blocked =
        acacia_scripting_core::dispatch::begin_managed_play_session().map_err(|error| error.to_string())?;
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

use super::{ManagedPlayOwnerError, ManagedPlayShutdownError};

#[derive(Debug, thiserror::Error)]
pub(crate) enum BeginGenerationError {
    #[error("managed play session has no administrative dispatcher")]
    MissingAdminDispatcher,
    #[error("managed play begin-generation failed with code {code}")]
    BeginGenerationFailed { code: i32 },
}

pub(crate) fn activate_managed_play_generation(
    scope: &mut acacia_script_cs::ffi::world_ptr::WorldScope,
) -> Result<(), BeginGenerationError> {
    invoke_managed_play_begin_generation(scope)?;
    // A reload that starts a generation has ended the scripts an earlier failure
    // saved, and carries on with their state.
    #[cfg(not(target_arch = "wasm32"))]
    scope.with_mut(|world| {
        if let Some(mut session) = world.get_resource_mut::<ManagedPlaySessionOwner>() {
            session.retry_snapshot = None;
        }
    });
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
    app.world.insert_resource(PackagedManagedPlayShutdownRegistered);
    app.add_shutdown_hook("managed-play", |world| {
        if world.get_resource::<ManagedPlaySessionOwner>().is_none() {
            return Ok(());
        }
        super::teardown_managed_play(world)?;
        Ok(())
    });
}

pub(crate) fn cancel_managed_play_session_start(world: &mut acacia_ecs::World, owner: u64) {
    world.remove_resource::<ManagedPlaySessionOwner>();
    let _ = ACTIVE_MANAGED_PLAY_OWNER.compare_exchange(owner, 0, Ordering::SeqCst, Ordering::SeqCst);
    let previously_blocked = MANAGED_PLAY_STARTS_PREVIOUSLY_BLOCKED.swap(false, Ordering::SeqCst);
    acacia_scripting_core::dispatch::cancel_managed_play_start(previously_blocked);
}

pub(in crate::managed_scripts) fn validate_managed_play_owner(
    world: &acacia_ecs::World,
    operation: &'static str,
) -> Result<u64, ManagedPlayOwnerError> {
    let owner = world
        .get_resource::<ManagedPlaySessionOwner>()
        .ok_or(ManagedPlayOwnerError::NoSessionOwned)?
        .id;
    if ACTIVE_MANAGED_PLAY_OWNER.load(Ordering::SeqCst) != owner {
        return Err(ManagedPlayOwnerError::StaleSession);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(runtime) = world.get_resource::<ManagedCoreClrRuntimeResource>() {
        runtime.validate_play_owner(operation)?;
    }
    #[cfg(target_arch = "wasm32")]
    let _ = operation;
    Ok(owner)
}

pub(super) fn finish_managed_play_shutdown(world: &mut acacia_ecs::World) -> Result<(), ManagedPlayShutdownError> {
    let owner = validate_managed_play_owner(world, "finish managed play shutdown")?;
    ACTIVE_MANAGED_PLAY_OWNER
        .compare_exchange(owner, 0, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| ManagedPlayOwnerError::OwnerChangedDuringShutdown)?;
    world.remove_resource::<ManagedPlaySessionOwner>();
    MANAGED_PLAY_STARTS_PREVIOUSLY_BLOCKED.store(false, Ordering::SeqCst);
    acacia_scripting_core::dispatch::finish_managed_play_session();
    Ok(())
}

#[cfg(test)]
pub(super) fn reset_managed_play_for_tests() {
    ACTIVE_MANAGED_PLAY_OWNER.store(0, Ordering::SeqCst);
    MANAGED_PLAY_STARTS_PREVIOUSLY_BLOCKED.store(false, Ordering::SeqCst);
    acacia_scripting_core::dispatch::finish_managed_play_session();
    acacia_scripting_core::dispatch::allow_managed_play_service_starts();
}

pub(super) fn begin_managed_play_shutdown(world: &mut acacia_ecs::World) -> Result<(), ManagedPlayShutdownError> {
    validate_managed_play_owner(world, "begin managed play shutdown")?;
    acacia_scripting_core::dispatch::block_managed_play_service_starts();
    invoke_managed_play_begin_exit(world)
}

pub(super) fn invoke_managed_play_exit(world: &mut acacia_ecs::World) -> Result<(), ManagedPlayShutdownError> {
    let exit = world
        .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
        .map(|play| play.exit)
        .ok_or(ManagedPlayShutdownError::MissingAdminDispatcher)?;
    let status = invoke_managed_play_administration(world, exit)?;
    if status == 0 {
        Ok(())
    } else {
        Err(ManagedPlayShutdownError::ExitFailed { code: status })
    }
}

fn invoke_managed_play_begin_exit(world: &mut acacia_ecs::World) -> Result<(), ManagedPlayShutdownError> {
    let begin_exit = world
        .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
        .map(|play| play.begin_exit)
        .ok_or(ManagedPlayShutdownError::MissingAdminDispatcher)?;
    let status = invoke_managed_play_administration(world, begin_exit)?;
    if status == 0 {
        Ok(())
    } else {
        Err(ManagedPlayShutdownError::BeginExitFailed { code: status })
    }
}

pub(super) fn invoke_managed_play_administration(
    world: &mut acacia_ecs::World,
    callback: extern "C" fn() -> i32,
) -> Result<i32, ManagedPlayShutdownError> {
    acacia_script_cs::ffi::world_ptr::enter_world(world, |_| callback())
        .ok_or(ManagedPlayShutdownError::WorldContextUnavailable)
}

fn invoke_managed_play_begin_generation(
    scope: &mut acacia_script_cs::ffi::world_ptr::WorldScope,
) -> Result<(), BeginGenerationError> {
    let begin_generation = scope
        .with_mut(|world| {
            world
                .get_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>()
                .map(|play| play.begin_generation)
        })
        .ok_or(BeginGenerationError::MissingAdminDispatcher)?;
    let status = begin_generation();
    if status == 0 {
        Ok(())
    } else {
        Err(BeginGenerationError::BeginGenerationFailed { code: status })
    }
}

pub(super) fn stop_native_play_services(_world: &mut acacia_ecs::World) -> Result<(), ManagedPlayShutdownError> {
    let mut errors: Vec<ManagedPlayShutdownError> = Vec::new();
    #[cfg(feature = "acacia-networking")]
    if let Some(net) = _world.get_resource::<acacia_net::NetSession>()
        && let Err(error) = net.stop_and_wait(std::time::Duration::from_secs(5))
    {
        errors.push(ManagedPlayShutdownError::StopNetworkSession(error));
    }
    if let Err(error) = acacia_scripting_core::dispatch::stop_managed_play_sessions(std::time::Duration::from_secs(5)) {
        errors.push(ManagedPlayShutdownError::StopStandaloneSessions(error));
    }
    #[cfg(feature = "acacia-http-server")]
    if let Some(server) = _world.get_resource::<acacia_http_server::HttpServer>()
        && let Err(error) = server.stop()
    {
        errors.push(ManagedPlayShutdownError::StopHttpServer(error));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(ManagedPlayShutdownError::combine(errors))
    }
}

/// Reset the native state a managed play session leaves, before C#'s play
/// exit frees every GC handle it holds. Managed UI listener slots go first,
/// so no slot keeps a handle that exit frees and the package resets then drop
/// the handles those slots queued.
pub(super) fn reset_native_play_administrative_state(
    _world: &mut acacia_ecs::World,
) -> Result<(), ManagedPlayShutdownError> {
    #[cfg(feature = "acacia-ui")]
    acacia_ui_mount::dom::ops::remove_listeners_of(_world, acacia_ui_api::UIListenerHostKind::Managed, None);
    acacia_script_cs::reset_administrative_state().map_err(ManagedPlayShutdownError::ResetAdministrativeState)?;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn shutdown_managed_play_runtime(world: &mut acacia_ecs::World) -> Result<(), ManagedPlayShutdownError> {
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
            .ok_or(ManagedPlayShutdownError::MissingCoreClrRuntime)?;
        runtime.validate_play_owner("shut down managed play runtime")?;
        (
            runtime.host,
            runtime.engine_dll.clone(),
            runtime.unload_gameplay_assembly,
        )
    };
    if unload_gameplay_assembly {
        acacia_script_cs::ffi::world_ptr::enter_world(world, |_| host.shutdown_gameplay_assembly(&engine_dll))
            .ok_or(ManagedPlayShutdownError::ShutdownWorldContextUnavailable)?
            .map_err(ManagedPlayShutdownError::ShutdownGameplayAssembly)?;
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub(super) fn shutdown_managed_play_runtime(world: &mut acacia_ecs::World) -> Result<(), ManagedPlayShutdownError> {
    if world.get_resource::<ManagedWebRuntimeResource>().is_some() {
        Ok(())
    } else {
        Err(ManagedPlayShutdownError::MissingWebRuntime)
    }
}

pub(super) fn remove_managed_play_resources(world: &mut acacia_ecs::World) {
    if let Some(mut script_types) = world.get_resource_mut::<acacia_scripting_core::ScriptTypeMap>() {
        script_types.abort_registration_set();
    }
    if let Some(mut lifecycle) = world.get_resource_mut::<acacia_scripting_core::ManagedLifecycleRegistry>() {
        lifecycle.abort_registration_set();
    }
    if let Some(mut store) = world.get_resource_mut::<acacia_scripting_core::data_store::DataAssetStore>() {
        store.reset_registrations();
    }
    #[cfg(not(target_arch = "wasm32"))]
    world.remove_resource::<super::SessionSettingsFiles>();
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
