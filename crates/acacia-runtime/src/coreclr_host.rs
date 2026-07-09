#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct SharedCoreClrHostState {
    host: &'static acacia_scripting::hosting::bridge::CoreClrHost,
    engine_dll: Option<std::path::PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
static SHARED_CORECLR_HOST: std::sync::Mutex<Option<SharedCoreClrHostState>> =
    std::sync::Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
pub fn shared_coreclr_host(
    runtime_config: &std::path::Path,
) -> Result<
    &'static acacia_scripting::hosting::bridge::CoreClrHost,
    acacia_scripting::hosting::runtime::ScriptingError,
> {
    let mut state = SHARED_CORECLR_HOST.lock().map_err(|_| {
        acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(
            "CoreCLR host slot is poisoned".to_string(),
        )
    })?;
    if let Some(state) = state.as_ref() {
        return Ok(state.host);
    }

    let initialized = acacia_scripting::hosting::bridge::CoreClrHost::init(runtime_config)?;
    let initialized = Box::leak(Box::new(initialized));
    *state = Some(SharedCoreClrHostState {
        host: initialized,
        engine_dll: coreclr_owner_engine_dll(runtime_config),
    });
    Ok(initialized)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn shared_coreclr_engine_bridge_dll(
    requested_engine_dll: &std::path::Path,
) -> Result<std::path::PathBuf, acacia_scripting::hosting::runtime::ScriptingError> {
    let state = SHARED_CORECLR_HOST.lock().map_err(|_| {
        acacia_scripting::hosting::runtime::ScriptingError::ManagedLoadFailed(
            "CoreCLR host slot is poisoned".to_string(),
        )
    })?;
    let owner_engine_dll = state.as_ref().and_then(|state| state.engine_dll.as_deref());
    resolve_engine_bridge_dll(owner_engine_dll, requested_engine_dll)
}

#[cfg(not(target_arch = "wasm32"))]
fn coreclr_owner_engine_dll(runtime_config: &std::path::Path) -> Option<std::path::PathBuf> {
    runtime_config
        .parent()
        .map(|dir| dir.join("Acacia.Engine.dll"))
        .filter(|path| path.is_file())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn resolve_engine_bridge_dll(
    owner_engine_dll: Option<&std::path::Path>,
    requested_engine_dll: &std::path::Path,
) -> Result<std::path::PathBuf, acacia_scripting::hosting::runtime::ScriptingError> {
    match owner_engine_dll {
        Some(path) if path.is_file() => Ok(path.to_path_buf()),
        Some(path) => Err(
            acacia_scripting::hosting::runtime::ScriptingError::AssemblyNotFound(
                path.display().to_string(),
            ),
        ),
        None => Ok(requested_engine_dll.to_path_buf()),
    }
}
