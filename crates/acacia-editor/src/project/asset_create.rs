use std::path::{Path, PathBuf};

use acacia_asset::{ProjectImportStore, Sha256Digest};
use acacia_core::AssetId;
use acacia_import::{ImportOptions, ImportOutcome, ProjectImportService};
use acacia_paths::project_relative::writable_project_relative_file;

use crate::data_fields::{DataTypeSchema, builtin_engine_data_schema};
use crate::state::EditorState;

use super::asset_import::register_new_sources;
use super::asset_lifecycle::{
    asset_entries_after_edit, begin_journaled_asset_write, canonical_source_asset_type, committed_generation,
};
use super::asset_registry::publish_registered_asset;
use super::data_types::package_editor_of_data_type;
use super::journal::{AssetFileRewrite, AssetFilesystemOperation, take_back_files};
use super::paths::{open_project_dir_from_state, write_project_file_atomically};
use super::{EditorProjectError, load_data_asset_manifest, normalize_asset_stem};

/// A new project-relative asset file and its exact bytes to write and import.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NewProjectAssetFile {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// Create and import a batch of new project asset files in one `ImportTransaction`
/// and one journaled [`AssetFilesystemOperation`].
///
/// `initial_files` are written and imported first so their assigned [`AssetId`]s
/// are available to `build_dependent_files` (for example, terrain tiles created
/// before the terrain data asset that references their IDs). Undo removes every
/// created file and restores the prior import generation; redo recreates every
/// file byte-for-byte and restores the post-create import generation with the
/// exact same asset IDs. As any import does, it settles the import diagnostics
/// of what it imported and shows the project's shader and material compile
/// failures as they now stand.
pub fn create_project_assets_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    label: &str,
    initial_files: Vec<NewProjectAssetFile>,
    build_dependent_files: impl FnOnce(&[(String, AssetId)]) -> Result<Vec<NewProjectAssetFile>, EditorProjectError>,
) -> Result<(AssetFilesystemOperation, Vec<(String, AssetId)>), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (write, before_generation_sha256) = begin_journaled_asset_write(&project_dir)?;
    drop(write);

    let mut written: Vec<(PathBuf, Option<&[u8]>)> = Vec::new();
    let mut created_records: Vec<(PathBuf, Vec<u8>, AssetId)> = Vec::new();
    let mut outcomes: Vec<ImportOutcome> = Vec::new();

    let result: Result<Vec<(String, AssetId)>, EditorProjectError> = (|| {
        let mut initial_written: Vec<(String, PathBuf, Vec<u8>)> = Vec::with_capacity(initial_files.len());
        for item in initial_files {
            let (rel_path, abs_file) = write_new_source(&project_dir, &item.path, &item.bytes)?;
            written.push((abs_file.clone(), None));
            initial_written.push((rel_path, abs_file, item.bytes));
        }

        let mut transaction = service.begin()?;
        let mut initial_ids: Vec<(String, AssetId)> = Vec::with_capacity(initial_written.len());
        for (rel_path, abs_file, bytes) in initial_written {
            let outcome = transaction.import_file_with_options(&abs_file, ImportOptions { force: false })?;
            initial_ids.push((rel_path, outcome.asset_id));
            created_records.push((abs_file, bytes, outcome.asset_id));
            outcomes.push(outcome);
        }

        let dependent_files = build_dependent_files(&initial_ids)?;
        let mut dependent_written: Vec<(String, PathBuf, Vec<u8>)> = Vec::with_capacity(dependent_files.len());
        for item in dependent_files {
            let (rel_path, abs_file) = write_new_source(&project_dir, &item.path, &item.bytes)?;
            written.push((abs_file.clone(), None));
            dependent_written.push((rel_path, abs_file, item.bytes));
        }

        let mut all_ids = initial_ids;
        for (rel_path, abs_file, bytes) in dependent_written {
            let outcome = transaction.import_file_with_options(&abs_file, ImportOptions { force: false })?;
            all_ids.push((rel_path, outcome.asset_id));
            created_records.push((abs_file, bytes, outcome.asset_id));
            outcomes.push(outcome);
        }

        transaction.commit()?;
        Ok(all_ids)
    })();

    let all_ids = match result {
        Ok(ids) => ids,
        Err(error) => return Err(take_back_files(error, Some(&project_dir), &written, &[])),
    };

    let store = ProjectImportStore::open(&project_dir)?;
    let operation = record_created_files(
        service,
        state,
        label,
        project_dir,
        before_generation_sha256,
        &store,
        created_records,
    )?;
    state.clear_asset_import_diagnostics_for_outcomes(&outcomes);
    if let Some(manifest) = store.manifest(service.target()) {
        state.sync_compiled_asset_diagnostics(manifest, &[]);
    }
    Ok((operation, all_ids))
}

/// Write `bytes` to the new project file `path` and import it, as the undo
/// step that creates it: undo takes the file and its asset away, redo puts
/// both back. The project's other new sources are registered first. An
/// import that fails takes the file away again. Once the registry holds the
/// asset it is created, also when another asset of the project can't be read.
pub fn create_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    path: &str,
    bytes: &[u8],
) -> Result<(AssetFilesystemOperation, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    register_new_sources(service, state, &project_dir)?;
    let file = NewProjectAssetFile {
        path: path.to_owned(),
        bytes: bytes.to_vec(),
    };
    let (operation, created) =
        create_project_assets_journaled(service, state, &creation_label(path), vec![file], |_| Ok(Vec::new()))?;
    let (_, asset_id) = created
        .into_iter()
        .next()
        .ok_or_else(|| EditorProjectError::AssetNotFound(path.to_owned()))?;
    Ok((operation, asset_id))
}

/// Write `bytes` to the new project file `path` and register it under
/// the type it names, as [`create_project_asset`] does but leaving its import
/// for later. A source that can't be registered is taken away again.
pub fn create_unimported_project_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    path: &str,
    bytes: &[u8],
) -> Result<(AssetFilesystemOperation, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let (path, file) = write_new_source(&project_dir, path, bytes)?;
    register_new_source_journaled(service, state, project_dir, &path, file, bytes.to_vec())
}

/// Register `file`, the new source written with `bytes` at the project path
/// `path`, under the type it names, as the undo step that creates it. A
/// source that can't be registered is taken away again.
pub(super) fn register_new_source_journaled(
    service: &ProjectImportService,
    state: &mut EditorState,
    project_dir: PathBuf,
    path: &str,
    file: PathBuf,
    bytes: Vec<u8>,
) -> Result<(AssetFilesystemOperation, AssetId), EditorProjectError> {
    let registered = begin_journaled_asset_write(&project_dir).and_then(|(write, before_generation_sha256)| {
        drop(write);
        let type_name = canonical_source_asset_type(&file, path)?;
        let store = publish_registered_asset(service, &project_dir, path, &type_name)?;
        let asset_id = store
            .registry()
            .lookup_by_path(path)
            .map(|entry| entry.id())
            .ok_or_else(|| EditorProjectError::AssetNotFound(path.to_owned()))?;
        Ok((before_generation_sha256, store, asset_id))
    });
    let (before_generation_sha256, store, asset_id) =
        registered.map_err(|error| take_back_files(error, Some(&project_dir), &[(file.clone(), None)], &[]))?;
    let operation = record_created_files(
        service,
        state,
        &creation_label(path),
        project_dir,
        before_generation_sha256,
        &store,
        vec![(file, bytes, asset_id)],
    )?;
    Ok((operation, asset_id))
}

/// The undo step of the files `created`, each with its bytes and asset, which
/// took the project from the import generation `before_generation_sha256` to
/// the one `store` holds: undo removes them, redo writes them again.
fn record_created_files(
    service: &ProjectImportService,
    state: &mut EditorState,
    label: &str,
    project_dir: PathBuf,
    before_generation_sha256: Sha256Digest,
    store: &ProjectImportStore,
    created: Vec<(PathBuf, Vec<u8>, AssetId)>,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let after_generation_sha256 = committed_generation(store)?;
    let rewrites = created
        .into_iter()
        .map(|(file, bytes, asset_id)| AssetFileRewrite {
            reimport_file: file.clone(),
            file,
            asset_id,
            before_bytes: None,
            after_bytes: bytes,
        })
        .collect();
    let assets = asset_entries_after_edit(service, state, &project_dir, store);
    let transaction_id = state.record_asset_filesystem_edit(label.to_owned(), assets);
    state.report_info(format!("{label}."), "assets");
    Ok(AssetFilesystemOperation {
        transaction_id,
        label: label.to_owned(),
        project_dir,
        before_generation_sha256,
        after_generation_sha256,
        moves: Vec::new(),
        rewrites,
    })
}

/// The undo step that creates the asset at `path`, named for it as the
/// Create menu names a new asset: `Create <file name up to its first dot>`.
fn creation_label(path: &str) -> String {
    let name = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path);
    let stem = name.split('.').next().unwrap_or(name);
    format!("Create {stem}")
}

/// Write `bytes` to `path`, which no project file may hold yet. Answers the
/// normalized path and the file.
fn write_new_source(project_dir: &Path, path: &str, bytes: &[u8]) -> Result<(String, PathBuf), EditorProjectError> {
    let (path, file) = writable_project_relative_file(project_dir, path)?;
    if file.exists() {
        return Err(EditorProjectError::AssetPathExists(file.display().to_string()));
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_project_file_atomically(&file, bytes)?;
    Ok((path, file))
}

/// Create an unlit material asset at `assets/materials/<name>.acaciadata` with
/// the given base color and import it so it loads at runtime, as one undo
/// step. Returns the step and the new asset's project-relative path and id.
pub fn create_material_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
    base_color: [f32; 4],
) -> Result<(AssetFilesystemOperation, (String, AssetId)), EditorProjectError> {
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/materials/{stem}.acaciadata");
    let [r, g, b, a] = base_color;
    let content = format!(
        "type = \"acacia.material.unlitmaterial\"\n\nbase_color = [{r}, {g}, {b}, {a}]\nalpha_mode = \"opaque\"\n"
    );
    let (operation, asset_id) = create_project_asset(service, state, &relative_path, content.as_bytes())?;
    state.report_info(format!("Created material {stem}."), "assets");
    Ok((operation, (relative_path, asset_id)))
}

/// Create a data asset at `assets/data/<stem>.acaciadata` for the harvested or
/// built-in engine data type named by `type_name` (its short or fully qualified
/// name) and import it so it loads at runtime, as one undo step. The file is a
/// flat TOML document: a `type` header, the short name of a project type or the
/// catalog key of an engine type, followed by one line per schema field seeded with the schema's default for it, else
/// a zero value, that round-trips through the inspector's parser.
pub fn create_data_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    type_name: &str,
    name: &str,
) -> Result<(AssetFilesystemOperation, (String, AssetId)), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let manifest = load_data_asset_manifest(&project_dir);
    let (type_header, schema) = manifest
        .lookup(type_name)
        .map(|schema| (schema.name.clone(), schema.clone()))
        .or_else(|| builtin_engine_data_schema(type_name).map(|schema| (schema.full_name.clone(), schema)))
        .ok_or_else(|| match package_editor_of_data_type(type_name) {
            Some(editor) => EditorProjectError::PackageEditorDataType {
                data_type: type_name.to_string(),
                editor,
            },
            None => EditorProjectError::UnknownDataType(type_name.to_string()),
        })?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/data/{stem}.acaciadata");
    let (operation, asset_id) = create_project_asset(
        service,
        state,
        &relative_path,
        default_data_asset_document(&type_header, &schema).as_bytes(),
    )?;
    state.report_info(format!("Created {} data asset {stem}.", schema.name), "assets");
    Ok((operation, (relative_path, asset_id)))
}

/// Build the initial TOML body for a freshly created data asset.
fn default_data_asset_document(type_header: &str, schema: &DataTypeSchema) -> String {
    let mut document = format!("type = \"{type_header}\"\n");
    if !schema.fields.is_empty() {
        document.push('\n');
        for field in &schema.fields {
            let value = match &field.default {
                Some(value) => value.to_string(),
                None => match default_field_toml(&field.ty) {
                    Some(value) => value,
                    None => continue,
                },
            };
            document.push_str(&field.key);
            document.push_str(" = ");
            document.push_str(&value);
            document.push('\n');
        }
    }
    document
}

/// The zero/default value for a harvested field type, rendered as a TOML
/// literal, or `None` for a `[Reference]`: a null reference is an absent key.
fn default_field_toml(ty: &acacia_api_desc::FieldType) -> Option<String> {
    use acacia_api_desc::FieldType;

    Some(match ty {
        FieldType::Bool => "false".to_string(),
        FieldType::I8
        | FieldType::I16
        | FieldType::I32
        | FieldType::I64
        | FieldType::U8
        | FieldType::U16
        | FieldType::U32
        | FieldType::U64 => "0".to_string(),
        FieldType::F32 | FieldType::F64 => "0.0".to_string(),
        FieldType::String | FieldType::AssetRef { .. } | FieldType::EntityRef | FieldType::ComponentRef { .. } => {
            "\"\"".to_string()
        }
        FieldType::Reference { .. } => return None,
        FieldType::Vec2 => "[0.0, 0.0]".to_string(),
        FieldType::Vec3 => "[0.0, 0.0, 0.0]".to_string(),
        FieldType::Vec4 => "[0.0, 0.0, 0.0, 0.0]".to_string(),
        FieldType::Quat => "[0.0, 0.0, 0.0, 1.0]".to_string(),
        FieldType::Color => "[0.0, 0.0, 0.0, 1.0]".to_string(),
        FieldType::Enum { variants, .. } => match variants.first() {
            Some(variant) => format!("\"{variant}\""),
            None => "\"\"".to_string(),
        },
        FieldType::Array { .. } => "[]".to_string(),
        FieldType::Table { .. } | FieldType::Bytes | FieldType::Custom { .. } => "\"\"".to_string(),
    })
}
