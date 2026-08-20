//! Refreshing a project's native (Rust) manifests outside play.
//!
//! The manifest is what tells the editor which Rust scripts a project has, so it
//! has to exist before the first play session - otherwise a freshly opened
//! project with built plugins shows no Rust scripts in the attach list. This
//! rebuilds it from the dylibs already on disk: no cargo, no world, no play
//! session.
//!
//! Loading a plugin dylib runs the plugin's own code in the calling process,
//! which is why this lives here and is invoked by hosts explicitly rather than
//! from inside a project open (a recent-projects scan opens projects too, and
//! must never load their code).

use std::path::Path;

use super::{app_stack, native_manifest, native_play, project_config, SCRIPTS_DIR};

/// What a [`refresh_native_script_manifest`] call did.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NativeScriptManifestRefresh {
    /// The project declares no native plugins; stale manifests were deleted so
    /// removed plugins stop exposing ghost scripts or data schemas.
    NoPlugins,
    /// The named package has no compiled dev dylib yet, so nothing could be read
    /// and the manifest on disk was left exactly as it was. Not a fault: a
    /// project is unbuilt until its first build.
    NotBuilt { plugin: String },
    /// The manifest was rewritten from this many loaded plugin dylibs.
    Written { plugins: usize },
}

/// Rewrite `project_root`'s native manifests from its prebuilt plugin dylibs.
///
/// Never builds anything and never enters play. The dylibs are loaded into a
/// scratch `App` whose script libraries are then retained for the process
/// lifetime, exactly as a play session retains them - the registered script
/// pointers must outlive any unload.
pub fn refresh_native_script_manifest(
    project_root: &Path,
) -> Result<NativeScriptManifestRefresh, String> {
    let plugins =
        project_config::resolve_native_plugins(project_root).map_err(|error| error.to_string())?;
    let scripts_dir = project_root.join(SCRIPTS_DIR);
    if plugins.is_empty() {
        remove_stale_manifest(&scripts_dir)?;
        return Ok(NativeScriptManifestRefresh::NoPlugins);
    }
    if let Some(plugin) = plugins
        .iter()
        .find(|plugin| !native_play::dylib_path(plugin).exists())
    {
        return Ok(NativeScriptManifestRefresh::NotBuilt {
            plugin: plugin.package_name.clone(),
        });
    }

    // The project's engine packages are deliberately *not* applied first: the
    // manifest is written from the native script registry, which the plugins fill
    // during `wire`, and no engine package participates in that registration.
    // Applying them would additionally open a GPU device for any project that
    // selects the render package - a heavy, failable side effect for a manifest
    // read.
    let mut app = app_stack::build_scripting_app();
    native_play::load_and_wire(&mut app, &plugins)?;
    native_play::write_manifest(&app, &scripts_dir)?;
    Ok(NativeScriptManifestRefresh::Written {
        plugins: plugins.len(),
    })
}

fn remove_stale_manifest(scripts_dir: &Path) -> Result<(), String> {
    for (file_name, kind) in [
        (native_manifest::FILE_NAME, "behavior"),
        (native_manifest::DATA_FILE_NAME, "data"),
    ] {
        let path = scripts_dir.join(file_name);
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "remove stale native {kind} manifest {}: {error}",
                    path.display()
                ));
            }
        }
    }
    Ok(())
}
