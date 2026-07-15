use acacia_app::App;

use crate::coreclr_host::{shared_coreclr_host, CoreClrPlayLease};

pub(super) struct ManagedCoreClrRuntimeResource {
    pub(super) host: &'static acacia_scripting::hosting::bridge::CoreClrHost,
    pub(super) engine_dll: std::path::PathBuf,
    pub(super) play_lease: Option<CoreClrPlayLease>,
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

pub(super) fn load_coreclr_scripts(app: &mut App, scripts_dir: &std::path::Path) {
    let Some(runtime_config) = first_coreclr_runtime_config(scripts_dir) else {
        return;
    };
    let Some(assembly_stem) = coreclr_runtime_config_stem(&runtime_config) else {
        tracing::error!(
            "failed to determine CoreCLR assembly name from {}",
            runtime_config.display()
        );
        return;
    };
    let assembly = scripts_dir.join(format!("{assembly_stem}.dll"));
    let engine_dll = scripts_dir.join("Acacia.Engine.dll");

    let result = (|| -> Result<(), acacia_scripting::hosting::runtime::ScriptingError> {
        let host = shared_coreclr_host(&runtime_config)?;
        {
            let Some(_world_guard) = acacia_scripting::ffi::world_ptr::enter_world_ptr(
                &mut app.world as *mut acacia_ecs::World,
            ) else {
                return Err(acacia_scripting::hosting::runtime::ScriptingError::LoadFailed(-1));
            };
            host.initialize_project_assembly(&assembly)?;
        }
        let (dispatcher, data_dispatcher, play_dispatcher) =
            host.resolve_project_dispatchers(&assembly, &assembly_stem)?;
        app.world.insert_resource(dispatcher);
        app.world.insert_resource(data_dispatcher);
        app.world.insert_resource(play_dispatcher);
        app.world.insert_resource(ManagedCoreClrRuntimeResource {
            host,
            engine_dll,
            play_lease: None,
        });
        acacia_scripting::reconcile_managed_lifecycle_graph(app);
        Ok(())
    })();

    match result {
        Ok(()) => tracing::info!("loaded CoreCLR scripts from {}", assembly.display()),
        Err(err) => tracing::error!("failed to load CoreCLR scripts: {err}"),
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
