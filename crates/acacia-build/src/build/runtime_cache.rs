use std::path::{Path, PathBuf};

/// Cargo records workspace-relative source paths and checks their mtimes. A
/// project switching engine checkouts must not reuse a newer artifact built
/// from a different checkout whose same-named source files were older.
pub(super) fn engine_source_cache(
    cache_root: &Path,
    engine_root: &Path,
) -> std::io::Result<PathBuf> {
    let canonical_root = engine_root.canonicalize()?;
    let identity = acacia_asset::hash_bytes(canonical_root.as_os_str().as_encoded_bytes());
    Ok(cache_root.join(identity.as_str()))
}

pub(super) fn configure_shared_host_build(
    ctx: &super::BuildContext,
    host_dir: &Path,
    target: Option<&str>,
    command: &mut std::process::Command,
) -> Result<acacia_project::native_plugins::SharedBuildDir, super::CliError> {
    let engine = acacia_project::native_plugins::EngineSource {
        root: super::workspace_root(),
        identity: ctx.engine_identity.clone(),
    };
    let cancellation = ctx.process_cancellation.as_ref();
    let directory = acacia_project::native_plugins::shared_build_directory(
        &engine,
        host_dir,
        target,
        ctx.process_deadline,
        &|| cancellation.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire)),
    )?;
    command.env("CARGO_BUILD_BUILD_DIR", directory.path());
    Ok(directory)
}

#[cfg(test)]
#[path = "../tests/build/runtime_cache.rs"]
mod tests;
