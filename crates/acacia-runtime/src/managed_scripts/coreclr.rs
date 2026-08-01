use acacia_app::App;

use crate::coreclr_host::{claim_coreclr_play_session, shared_coreclr_host, CoreClrPlayLease};

pub(super) struct ManagedCoreClrRuntimeResource {
    pub(super) host: &'static acacia_script_cs::hosting::bridge::CoreClrHost,
    pub(super) engine_dll: std::path::PathBuf,
    pub(super) play_lease: Option<CoreClrPlayLease>,
    pub(super) unload_gameplay_assembly: bool,
}

impl ManagedCoreClrRuntimeResource {
    pub(super) fn validate_play_owner(&self, operation: &str) -> Result<(), String> {
        self.play_lease
            .as_ref()
            .ok_or_else(|| "no owned CoreCLR managed play session is loaded".to_string())?
            .validate(operation)
    }
}

impl acacia_ecs::Resource for ManagedCoreClrRuntimeResource {}

pub(super) fn load_coreclr_scripts(
    app: &mut App,
    scripts_dir: &std::path::Path,
) -> Result<(), String> {
    let Some(runtime_config) = first_coreclr_runtime_config(scripts_dir) else {
        return Ok(());
    };
    let Some(assembly_stem) = coreclr_runtime_config_stem(&runtime_config) else {
        return Err(format!(
            "failed to determine CoreCLR assembly name from {}",
            runtime_config.display()
        ));
    };
    let assembly = scripts_dir.join(format!("{assembly_stem}.dll"));
    let engine_dll = scripts_dir.join("Acacia.Engine.dll");

    let play_lease = claim_coreclr_play_session()
        .map_err(|error| format!("failed to claim CoreCLR managed play ownership: {error}"))?;
    let owner = super::play::begin_managed_play_session()?;
    app.world
        .insert_resource(super::play::ManagedPlaySessionOwner(owner));
    super::play::register_packaged_managed_play_shutdown(app);
    let host = match shared_coreclr_host(
        &runtime_config,
        acacia_script_cs::hosting::abi::ManagedHostKind::Player,
    ) {
        Ok(host) => host,
        Err(error) => {
            super::play::cancel_managed_play_session_start(&mut app.world, owner);
            return Err(format!("failed to load CoreCLR scripts: {error}"));
        }
    };
    let play_dispatcher = match host.resolve_play_dispatcher(&engine_dll) {
        Ok(dispatcher) => dispatcher,
        Err(error) => {
            super::play::cancel_managed_play_session_start(&mut app.world, owner);
            return Err(format!(
                "failed to resolve CoreCLR play administration: {error}"
            ));
        }
    };
    app.world.insert_resource(play_dispatcher);
    app.world.insert_resource(ManagedCoreClrRuntimeResource {
        host,
        engine_dll,
        play_lease: Some(play_lease),
        unload_gameplay_assembly: false,
    });

    let Some(_world_guard) =
        acacia_script_cs::ffi::world_ptr::enter_world_ptr(&mut app.world as *mut acacia_ecs::World)
    else {
        app.world
            .remove_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>();
        app.world.remove_resource::<ManagedCoreClrRuntimeResource>();
        super::play::cancel_managed_play_session_start(&mut app.world, owner);
        return Err("failed to load CoreCLR scripts: world pointer is unavailable".to_string());
    };
    if let Err(error) = super::play::activate_managed_play_generation(&app.world) {
        drop(_world_guard);
        return Err(rollback_coreclr_load(
            &mut app.world,
            format!("failed to activate CoreCLR managed play generation: {error}"),
        ));
    }

    let initialization = host.initialize_project_assembly(&assembly);
    if let Err(error) = initialization {
        drop(_world_guard);
        return Err(rollback_coreclr_load(
            &mut app.world,
            format!(
                "failed to initialize CoreCLR scripts: {}",
                managed_bootstrap_detail(error)
            ),
        ));
    }
    let dispatchers = host.resolve_project_dispatchers(&assembly, &assembly_stem);
    drop(_world_guard);
    let (dispatcher, data_dispatcher, play_dispatcher) = match dispatchers {
        Ok(dispatchers) => dispatchers,
        Err(error) => {
            return Err(rollback_coreclr_load(
                &mut app.world,
                format!("failed to resolve CoreCLR script dispatchers: {error}"),
            ));
        }
    };
    app.world.insert_resource(dispatcher);
    app.world.insert_resource(data_dispatcher);
    app.world.insert_resource(play_dispatcher);
    acacia_script_cs::reconcile_managed_lifecycle_graph(app);
    tracing::info!("loaded CoreCLR scripts from {}", assembly.display());
    Ok(())
}

fn managed_bootstrap_detail(
    fallback: acacia_script_cs::hosting::runtime::ScriptingError,
) -> String {
    let detail = std::env::var("ACACIA_MANAGED_BOOTSTRAP_ERROR")
        .ok()
        .map(|detail| detail.trim().to_owned())
        .filter(|detail| !detail.is_empty());
    match detail {
        Some(detail) => {
            std::env::remove_var("ACACIA_MANAGED_BOOTSTRAP_ERROR");
            detail
        }
        None => fallback.to_string(),
    }
}

fn rollback_coreclr_load(world: &mut acacia_ecs::World, error: String) -> String {
    match super::play::teardown_managed_play(world) {
        Ok(_) => {
            world.remove_resource::<acacia_script_cs::dispatch::ScriptDispatcher>();
            world.remove_resource::<acacia_script_cs::data_dispatch::DataDispatcher>();
            world.remove_resource::<acacia_script_cs::dispatch::ManagedPlayDispatcher>();
            world.remove_resource::<ManagedCoreClrRuntimeResource>();
            error
        }
        Err(cleanup_error) => format!("{error}; cleanup failed: {cleanup_error}"),
    }
}

pub(super) fn first_coreclr_runtime_config(
    scripts_dir: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let mut files = super::collect_files(scripts_dir).ok()?;
    files.sort();
    files.into_iter().find(|path| {
        path.file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.ends_with(".runtimeconfig.json"))
    })
}

pub(super) fn coreclr_runtime_config_stem(path: &std::path::Path) -> Option<String> {
    path.file_name()
        .and_then(|value| value.to_str())
        .and_then(|value| value.strip_suffix(".runtimeconfig.json"))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::managed_bootstrap_detail;

    #[test]
    fn bootstrap_detail_reports_managed_exception_text_once() {
        std::env::remove_var("ACACIA_MANAGED_BOOTSTRAP_ERROR");
        let fallback = acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1);
        assert_eq!(
            managed_bootstrap_detail(fallback),
            acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1).to_string()
        );

        std::env::set_var(
            "ACACIA_MANAGED_BOOTSTRAP_ERROR",
            "  System.TypeInitializationException: registration failed\n   at Register()  ",
        );
        assert_eq!(
            managed_bootstrap_detail(
                acacia_script_cs::hosting::runtime::ScriptingError::LoadFailed(-1)
            ),
            "System.TypeInitializationException: registration failed\n   at Register()"
        );
        assert!(std::env::var_os("ACACIA_MANAGED_BOOTSTRAP_ERROR").is_none());
    }
}
