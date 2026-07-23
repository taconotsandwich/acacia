use std::path::{Path, PathBuf};

use acacia_app::{app::DylibRegistry, App};
use acacia_runtime::NativeScriptHost;

pub(super) fn setup(
    app: &mut App,
    plugins: &[(String, PathBuf)],
    scripts_dir: &Path,
) -> Result<(), String> {
    let mut loaded = Vec::with_capacity(plugins.len());
    for (name, crate_dir) in plugins {
        let dylib = acacia_dylib::dylib_output_path(crate_dir, name, "debug");
        if !dylib.exists() {
            return Err(format!(
                "native plugin '{name}' has no compiled dylib at {}; build it with `cargo build` in {} before entering play",
                dylib.display(),
                crate_dir.display()
            ));
        }
        let loaded_name = app.load_dylib_plugin(&dylib).map_err(|error| {
            format!(
                "load native plugin '{name}' from {}: {error}",
                dylib.display()
            )
        })?;
        loaded.push(loaded_name);
    }

    NativeScriptHost::wire(app, &[])?;
    retain_script_libraries(app, &loaded);
    NativeScriptHost::attach_authored(app)?;
    if let Some(registry) = NativeScriptHost::registry(app) {
        super::native_manifest::write(&registry, scripts_dir)?;
    }
    Ok(())
}

fn retain_script_libraries(app: &mut App, loaded: &[String]) {
    let script_libraries = loaded
        .iter()
        .filter(|name| NativeScriptHost::plugin_bears_scripts(app, name))
        .cloned()
        .collect::<Vec<_>>();
    if let Some(registry) = app.world.get_resource_mut::<DylibRegistry>() {
        for name in script_libraries {
            registry.leak_library(&name);
        }
    }
}
