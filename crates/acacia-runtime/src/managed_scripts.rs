use acacia_app::App;

mod coreclr;
mod native_plugins;
mod nativeaot;
pub(crate) use native_plugins::{load_native_plugins, register_static_native_plugins};
mod play;
mod retry;
pub use play::{
    abort_managed_play, managed_play_is_loaded, reload_managed_play, setup_managed_play,
    teardown_managed_play, ManagedPlayScriptReloadMode, ManagedPlayScriptReloadReport,
};

pub(crate) fn load_managed_scripts(
    app: &mut App,
    data_dir: &std::path::Path,
) -> Result<(), String> {
    let Some(scripts_dir) = data_dir.parent().map(|parent| parent.join("scripts")) else {
        return Ok(());
    };
    if !scripts_dir.exists() {
        return Ok(());
    }
    // A CoreCLR (JIT) build stages a `*.runtimeconfig.json` next to the managed
    // assembly. A self-contained desktop release additionally stages the entire
    // CoreCLR runtime here (libcoreclr/libhostfxr and the framework `.dylib`s);
    // those must never be mistaken for a NativeAOT managed-script library. So
    // when a runtime config is present, host via CoreCLR and skip the native
    // library scan entirely. NativeAOT targets (Android `.so`, iOS static link)
    // stage no runtime config and fall through to the native loader.
    if coreclr::first_coreclr_runtime_config(&scripts_dir).is_some() {
        return coreclr::load_coreclr_scripts(app, &scripts_dir);
    }
    if nativeaot::load_native_scripts(app, &scripts_dir) {
        Ok(())
    } else {
        let has_files = collect_files(&scripts_dir)
            .map_err(|err| format!("failed to inspect managed scripts: {err}"))?
            .into_iter()
            .next()
            .is_some();
        if has_files {
            Err(format!(
                "scripts were staged in {}, but no managed runtime could be loaded",
                scripts_dir.display()
            ))
        } else {
            Ok(())
        }
    }
}

pub(super) fn collect_files(
    dir: &std::path::Path,
) -> Result<Vec<std::path::PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    collect_files_inner(dir, &mut files)?;
    Ok(files)
}

fn collect_files_inner(
    dir: &std::path::Path,
    files: &mut Vec<std::path::PathBuf>,
) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}
