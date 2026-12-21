//! Shared source-open, new-asset import, and TOML commit helpers for
//! animation3d authoring drafts (montage, motion database, retarget map).

use std::path::{Path, PathBuf};

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::{Asset, AssetId};
use acacia_import::ProjectImportService;
use acacia_loader::development::decode_failures;
use acacia_loader::{AssetError, AssetServer, DevelopmentCatalog};

use acacia_editor::project::{
    AssetDocument, AssetFilesystemOperation, EditorProjectError, import_project_asset, normalize_asset_stem,
    open_project_dir_from_state, resolve_asset_source_file,
};
use acacia_editor::state::EditorState;

/// Resolves `source` inside `project` when it points to an authored `.acaciadata`
/// file rather than an imported sub-asset fragment.
pub(crate) fn editable_source_path<E: From<EditorProjectError>>(
    project: &Path,
    source: &str,
    non_editable_message: &str,
    source_error: impl FnOnce(String) -> E,
) -> Result<PathBuf, E> {
    if source.contains('#') || Path::new(source).extension().and_then(|ext| ext.to_str()) != Some("acaciadata") {
        return Err(source_error(non_editable_message.to_owned()));
    }
    resolve_asset_source_file(project, source)?
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(source.into()).into())
}

/// Opens and parses an authored `.acaciadata` source asset from disk.
pub(crate) fn open_draft_source<D, E>(
    state: &EditorState,
    asset_id: AssetId,
    non_editable_message: &str,
    source_error: impl FnOnce(String) -> E,
    parse: impl FnOnce(&[u8]) -> Result<D, E>,
) -> Result<(PathBuf, D), E>
where
    E: From<EditorProjectError> + From<std::io::Error>,
{
    let project_dir = open_project_dir_from_state(state)?;
    let store = ProjectImportStore::open(&project_dir).map_err(EditorProjectError::from)?;
    let entry = store
        .registry()
        .lookup(asset_id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let path = editable_source_path(&project_dir, entry.path(), non_editable_message, source_error)?;
    let document = parse(&std::fs::read(&path)?)?;
    Ok((path, document))
}

/// Prepares a new `assets/animations/<stem>.acaciadata` destination and decodes
/// its initial imported clip.
pub(crate) fn prepare_animation_draft_creation<C, E>(
    state: &EditorState,
    target: &ImportTarget,
    name: &str,
    clip: AssetId,
    source_error: impl Fn(String) -> E + Copy,
) -> Result<(PathBuf, String, C), E>
where
    C: Asset + serde::de::DeserializeOwned,
    E: From<EditorProjectError>,
{
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/animations/{stem}.acaciadata");
    let path = project_dir.join(&relative_path);
    if path.exists() {
        return Err(EditorProjectError::AssetPathExists(path.display().to_string()).into());
    }
    let store = ProjectImportStore::open(&project_dir).map_err(EditorProjectError::from)?;
    let imported = read_imported::<C, E>(state, &store, target, clip, source_error)?;
    Ok((path, relative_path, imported))
}

/// Writes `bytes` to `path` and imports `relative_path`, removing the file if
/// import fails so creation stays atomic.
pub(crate) fn write_and_import_draft<E>(
    service: &ProjectImportService,
    state: &mut EditorState,
    path: &Path,
    relative_path: &str,
    bytes: &[u8],
) -> Result<AssetId, E>
where
    E: From<EditorProjectError> + From<std::io::Error>,
{
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, bytes)?;
    import_project_asset(service, state, relative_path, false).map_err(|error| {
        let _ = std::fs::remove_file(path);
        error.into()
    })
}

/// Commits an edited TOML `.acaciadata` draft back through `AssetDocument`
/// after checking that the backing source file matches `expected_path` and
/// `saved_bytes`.
pub(crate) struct DraftSourceRevision<'a> {
    pub(crate) asset_id: AssetId,
    pub(crate) expected_path: &'a Path,
    pub(crate) saved_bytes: &'a [u8],
    pub(crate) candidate_bytes: &'a [u8],
}

pub(crate) fn commit_draft_source_edit<E>(
    service: &ProjectImportService,
    state: &mut EditorState,
    revision: DraftSourceRevision<'_>,
    label_prefix: &str,
    external_change: E,
    source_error: impl Fn(String) -> E + Copy,
) -> Result<AssetFilesystemOperation, E>
where
    E: From<EditorProjectError>,
{
    let text = std::str::from_utf8(revision.candidate_bytes)
        .map_err(|error| source_error(error.to_string()))?
        .parse::<toml_edit::DocumentMut>()
        .map_err(|error| source_error(error.to_string()))?;
    let document = AssetDocument::open(state, &revision.asset_id.to_string())?;
    if document.source_file() != revision.expected_path {
        return Err(external_change);
    }
    let stem = revision
        .expected_path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| revision.asset_id.to_string());
    let saved = acacia_asset::hash_bytes(revision.saved_bytes);
    let operation = document.edit(
        service,
        state,
        format!("{label_prefix} {stem}"),
        Some(&saved),
        |source| {
            *source = text;
            Ok(())
        },
    )?;
    Ok(operation)
}

/// The bytes of an imported asset, checked to be of the type it is asked for.
pub(crate) fn read_imported_bytes<T: Asset, E: From<EditorProjectError>>(
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
    unreadable: impl Fn(String) -> E + Copy,
) -> Result<Vec<u8>, E> {
    let output = store
        .manifest(target)
        .and_then(|manifest| manifest.output(id))
        .ok_or_else(|| unreadable(format!("asset {id} has no imported output for {}", target.cache_key())))?;
    if output.type_name != T::TYPE_NAME {
        return Err(unreadable(format!(
            "asset {id} is {}, expected {}",
            output.type_name,
            T::TYPE_NAME
        )));
    }
    store
        .read_output(target, id)
        .map_err(EditorProjectError::from)?
        .ok_or_else(|| unreadable(format!("asset {id} is unavailable")))
}

/// An imported asset decoded. One that does not decode is reported to
/// `state` for the import service to import it again from source.
pub(crate) fn read_imported<T: Asset + serde::de::DeserializeOwned, E: From<EditorProjectError>>(
    state: &EditorState,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
    unreadable: impl Fn(String) -> E + Copy,
) -> Result<T, E> {
    let bytes = read_imported_bytes::<T, E>(store, target, id, unreadable)?;
    acacia_animation3d::asset_codec::decode(&bytes).map_err(|error| {
        let message = format!("cannot decode asset {id}: {error}");
        report_undecodable(state, store, target, id, &message);
        unreadable(message)
    })
}

/// Puts an imported asset on a preview's server. One that does not decode is
/// reported to `state` for the import service to import it again from
/// source.
pub(crate) fn load_imported<T: Asset, E: From<EditorProjectError>>(
    state: &EditorState,
    server: &mut AssetServer,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
    unreadable: impl Fn(String) -> E + Copy,
) -> Result<(), E> {
    if server.get_handle::<T>(id).is_none() {
        let bytes = read_imported_bytes::<T, E>(store, target, id, unreadable)?;
        let mut catalog = DevelopmentCatalog::new();
        catalog.register(id, T::TYPE_NAME, "project-import", None);
        server.add_catalog(catalog);
        let handle = server.load_from_bytes::<T>(id, &bytes);
        server.process_dependencies();
        if let Some(error) = acacia_loader::engine::handle_error(&handle)
            && matches!(*error, AssetError::Deserialize(_))
        {
            report_undecodable(state, store, target, id, &error.to_string());
        }
    }
    Ok(())
}

/// Report to `state` that the output `store` publishes for `id` in `target`
/// does not decode, for the import service to import it again from source.
pub(crate) fn report_undecodable(
    state: &EditorState,
    store: &ProjectImportStore,
    target: &ImportTarget,
    id: AssetId,
    message: &str,
) {
    if let Some(failed) = store.failed_load(target, id, message) {
        state.report_failed_load(failed);
    }
}

/// Report to `state` each load of `server`, a preview's own server that no
/// world drains, whose published output did not decode.
pub(crate) fn report_load_failures(
    state: &EditorState,
    server: &AssetServer,
    store: &ProjectImportStore,
    target: &ImportTarget,
) {
    for failed in decode_failures(&server.drain_events(), store, target) {
        state.report_failed_load(failed);
    }
}
