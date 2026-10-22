use super::*;

/// The model's file stem, the prefix of every generated node and class name.
/// Falls back to `Model` for a source path without a usable stem.
pub(super) fn model_file_stem(ctx: &ImportExecuteRequest) -> String {
    Path::new(ctx.source_path())
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Model")
        .to_string()
}

/// The model's source path relative to the asset root.
///
/// Read off the source key rather than the on-disk path: the key is already
/// normalized and `/`-separated, and a symlinked asset root makes the two paths
/// disagree while the key stays the same string the whole pipeline is keyed on.
#[cfg(all(feature = "mesh", feature = "animation"))]
pub(super) fn model_source_reference(ctx: &ImportExecuteRequest) -> String {
    let path = ctx.source_key().path_without_scheme();
    path.strip_prefix("assets/").unwrap_or(path).to_string()
}
