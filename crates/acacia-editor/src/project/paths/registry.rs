/// The source path of the asset registered at `path`, without its
/// sub-asset fragment.
pub fn source_path_from_registry_path(path: &str) -> String {
    path.split_once('#')
        .map(|(source, _)| source.to_string())
        .unwrap_or_else(|| path.to_string())
}
