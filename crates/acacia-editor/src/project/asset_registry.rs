use std::ops::Range;
use std::path::Path;

use acacia_asset::AssetKey;

use crate::state::{AssetEntry, EditorState};

use super::paths::{
    apply_asset_file_moves, editor_asset_trash_file, existing_project_relative_file,
    normalize_asset_file_name, normalize_asset_labels, normalize_asset_path,
    open_project_dir_from_state, parse_asset_id, registry_from_entries,
    remove_asset_entries_for_delete, retarget_same_source_asset_entries,
    source_path_from_registry_path, writable_project_relative_file, write_project_file_atomically,
};
use super::scripts::normalize_script_class_name;
use super::{
    asset_entries_from_registry, asset_entry_from_registry_entry, import_project_asset_sources,
    load_asset_registry_with_scan, load_data_asset_manifest, read_asset_registry,
    read_import_manifest, refresh_data_asset_type_names, stale_source_paths_from_assets,
    write_asset_registry, AssetFileMove, AssetFileRewrite, AssetFilesystemOperation,
    AssetLifecycleScan, EditorProjectError,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ManagedProjectAssetOutput {
    pub asset_id: String,
    pub path: String,
    pub type_name: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectAssetRefreshMode {
    ScanOnly,
    ImportStale,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectAssetRefreshOptions {
    pub mode: ProjectAssetRefreshMode,
}

impl ProjectAssetRefreshOptions {
    pub fn scan_only() -> Self {
        Self {
            mode: ProjectAssetRefreshMode::ScanOnly,
        }
    }

    pub fn import_stale() -> Self {
        Self {
            mode: ProjectAssetRefreshMode::ImportStale,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectAssetRefreshOutcome {
    pub asset_count: usize,
    pub stale_count: usize,
    pub imported_count: usize,
}

pub fn refresh_project_assets(
    state: &mut EditorState,
) -> Result<ProjectAssetRefreshOutcome, EditorProjectError> {
    refresh_project_assets_with_options(state, ProjectAssetRefreshOptions::scan_only())
}

pub fn refresh_project_assets_with_options(
    state: &mut EditorState,
    options: ProjectAssetRefreshOptions,
) -> Result<ProjectAssetRefreshOutcome, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let assets = load_asset_registry_with_scan(&project_dir, AssetLifecycleScan::Full)?;
    let stale_source_paths = stale_source_paths_from_assets(&assets);
    let stale_count = stale_source_paths.len();
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);

    let imported_count = match options.mode {
        ProjectAssetRefreshMode::ScanOnly => 0,
        ProjectAssetRefreshMode::ImportStale => {
            import_project_asset_sources(state, stale_source_paths)?.len()
        }
    };
    let asset_count = state.snapshot().assets.len();

    match options.mode {
        ProjectAssetRefreshMode::ScanOnly => {
            state.report_info("Asset registry refreshed.", "assets");
        }
        ProjectAssetRefreshMode::ImportStale if imported_count == 0 => {
            state.report_info(
                "Asset registry refreshed; no stale assets to reimport.",
                "assets",
            );
        }
        ProjectAssetRefreshMode::ImportStale => {
            state.report_info(
                format!("Asset registry refreshed and reimported {imported_count} stale assets."),
                "assets",
            );
        }
    }

    Ok(ProjectAssetRefreshOutcome {
        asset_count,
        stale_count,
        imported_count,
    })
}

/// Refresh asset rows after a successful script build without running a full
/// stale-import scan. Script builds only need newly reconciled source assets plus
/// the harvested data-asset schema; checking imported dependencies here makes
/// large Tiled projects block the editor even though no import was requested.
pub fn refresh_project_assets_after_script_build(
    state: &mut EditorState,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let assets = load_asset_registry_with_scan(&project_dir, AssetLifecycleScan::Fast)?;
    state.set_assets(assets);
    refresh_data_asset_type_names(state, &project_dir);
    Ok(())
}

pub fn register_project_asset(
    state: &mut EditorState,
    path: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    let registry_path = project_dir.join("assets.registry");
    let mut registry = read_asset_registry(&registry_path)?;
    registry.register(&relative_path);
    write_asset_registry(&registry_path, &registry)?;
    state.set_assets(asset_entries_from_registry(
        &project_dir,
        &registry,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Registered asset {relative_path}"), "assets");
    Ok(())
}

pub fn register_managed_project_asset(
    state: &mut EditorState,
    asset_id: &str,
    path: &str,
    type_name: &str,
) -> Result<(), EditorProjectError> {
    register_managed_project_assets(
        state,
        &[ManagedProjectAssetOutput {
            asset_id: asset_id.to_string(),
            path: path.to_string(),
            type_name: type_name.to_string(),
        }],
    )
}

pub fn register_managed_project_assets(
    state: &mut EditorState,
    outputs: &[ManagedProjectAssetOutput],
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let mut registry = read_asset_registry(&registry_path)?;
    let mut registered_paths = Vec::new();
    for output in outputs {
        let relative_path = normalize_asset_path(&output.path)?;
        let id = parse_asset_id(&output.asset_id)?;
        let key = AssetKey::project(&relative_path).map_err(|err| {
            EditorProjectError::AssetRegistry(acacia_asset::AssetRegistryError::InvalidAssetKey(
                err.to_string(),
            ))
        })?;
        registry.register_with_id_key_and_type(id, &relative_path, key, &output.type_name)?;
        registered_paths.push(relative_path);
    }

    write_asset_registry(&registry_path, &registry)?;
    state.set_assets(asset_entries_from_registry(
        &project_dir,
        &registry,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(
        format!("Registered managed assets {}", registered_paths.join(", ")),
        "assets",
    );
    Ok(())
}

pub fn get_project_asset_by_path(
    state: &EditorState,
    path: &str,
) -> Result<Option<AssetEntry>, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let relative_path = normalize_asset_path(path)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let import_manifest = read_import_manifest(&project_dir)?;
    let data_manifest = load_data_asset_manifest(&project_dir);
    Ok(registry
        .lookup_by_path(&relative_path)
        .cloned()
        .map(|entry| {
            asset_entry_from_registry_entry(
                &project_dir,
                &entry,
                &import_manifest,
                &data_manifest,
                AssetLifecycleScan::Fast,
            )
        })
        .transpose()?)
}

pub fn rename_project_asset(
    state: &mut EditorState,
    asset_id: &str,
    new_name: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let new_name = normalize_asset_file_name(new_name)?;
    let target_path = Path::new(&entry.path)
        .parent()
        .and_then(Path::to_str)
        .filter(|parent| !parent.is_empty())
        .map(|parent| format!("{}/{}", parent.replace('\\', "/"), new_name))
        .unwrap_or(new_name);
    move_project_asset(state, asset_id, &target_path)
}

pub fn rename_project_asset_journaled(
    state: &mut EditorState,
    asset_id: &str,
    new_name: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry = read_asset_registry(&project_dir.join("assets.registry"))?;
    let id = parse_asset_id(asset_id)?;
    let entry = registry
        .lookup(id)
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let new_name = normalize_asset_file_name(new_name)?;
    let target_path = Path::new(&entry.path)
        .parent()
        .and_then(Path::to_str)
        .filter(|parent| !parent.is_empty())
        .map(|parent| format!("{}/{}", parent.replace('\\', "/"), new_name))
        .unwrap_or(new_name);
    move_project_asset_journaled(state, asset_id, &target_path)
}

pub fn move_project_asset(
    state: &mut EditorState,
    asset_id: &str,
    target_path: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let registry = read_asset_registry(&registry_path)?;
    let id = parse_asset_id(asset_id)?;
    let mut entries = registry.all_entries().to_vec();
    let Some(index) = entries.iter().position(|entry| entry.id == id) else {
        return Err(EditorProjectError::AssetNotFound(asset_id.to_string()));
    };
    let source_path = entries[index].path.clone();
    let source_file_path = source_path_from_registry_path(&source_path);
    let target_path = normalize_asset_path(target_path)?;
    if source_file_path == target_path {
        state.report_info(format!("Asset already at {target_path}"), "assets");
        return Ok(());
    }

    retarget_same_source_asset_entries(&mut entries, &source_file_path, &target_path)?;
    let (_, source_file) = existing_project_relative_file(&project_dir, &source_file_path)?;
    let (_, target_file) = writable_project_relative_file(&project_dir, &target_path)?;
    if target_file.exists() {
        return Err(EditorProjectError::AssetPathExists(target_path));
    }
    let script_rename = prepare_script_class_rename(
        id,
        &source_file_path,
        &target_path,
        &source_file,
        &target_file,
    )?;
    if let Some(parent) = target_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::rename(&source_file, &target_file)?;
    if let Some(rewrite) = &script_rename.rewrite {
        write_project_file_atomically(&rewrite.file, &rewrite.after_bytes)?;
    }

    let registry = registry_from_entries(entries)?;
    write_asset_registry(&registry_path, &registry)?;
    state.set_assets(asset_entries_from_registry(
        &project_dir,
        &registry,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Moved asset to {target_path}"), "assets");
    report_script_rename_outcome(state, &script_rename);
    if is_csharp_source_move(&source_file_path, &target_path) {
        state.mark_scripts_dirty();
    }
    Ok(())
}

pub fn move_project_asset_journaled(
    state: &mut EditorState,
    asset_id: &str,
    target_path: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let registry = read_asset_registry(&registry_path)?;
    let before_registry_toml = registry.to_toml()?;
    let id = parse_asset_id(asset_id)?;
    let mut entries = registry.all_entries().to_vec();
    let Some(index) = entries.iter().position(|entry| entry.id == id) else {
        return Err(EditorProjectError::AssetNotFound(asset_id.to_string()));
    };
    let source_path = entries[index].path.clone();
    let source_file_path = source_path_from_registry_path(&source_path);
    let target_path = normalize_asset_path(target_path)?;
    if source_file_path == target_path {
        state.report_info(format!("Asset already at {target_path}"), "assets");
        return Ok(AssetFilesystemOperation {
            transaction_id: crate::EditorTransactionId::new(),
            label: format!("Move asset {source_file_path}"),
            project_dir,
            before_registry_toml: before_registry_toml.clone(),
            after_registry_toml: before_registry_toml,
            moves: Vec::new(),
            rewrites: Vec::new(),
        });
    }

    retarget_same_source_asset_entries(&mut entries, &source_file_path, &target_path)?;
    let (_, source_file) = existing_project_relative_file(&project_dir, &source_file_path)?;
    let (_, target_file) = writable_project_relative_file(&project_dir, &target_path)?;
    if target_file.exists() {
        return Err(EditorProjectError::AssetPathExists(target_path));
    }
    let script_rename = prepare_script_class_rename(
        id,
        &source_file_path,
        &target_path,
        &source_file,
        &target_file,
    )?;
    let file_move = AssetFileMove {
        from: source_file.clone(),
        to: target_file.clone(),
    };
    apply_asset_file_moves([file_move.clone()])?;
    if let Some(rewrite) = &script_rename.rewrite {
        write_project_file_atomically(&rewrite.file, &rewrite.after_bytes)?;
    }

    let after_registry = registry_from_entries(entries)?;
    let after_registry_toml = after_registry.to_toml()?;
    write_asset_registry(&registry_path, &after_registry)?;
    let transaction_id = state.record_asset_filesystem_edit(
        format!("Move asset {source_file_path}"),
        asset_entries_from_registry(&project_dir, &after_registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Moved asset to {target_path}"), "assets");
    report_script_rename_outcome(state, &script_rename);
    if is_csharp_source_move(&source_file_path, &target_path) {
        state.mark_scripts_dirty();
    }

    Ok(AssetFilesystemOperation {
        transaction_id,
        label: format!("Move asset {source_file_path}"),
        project_dir,
        before_registry_toml,
        after_registry_toml,
        moves: vec![file_move],
        rewrites: script_rename.rewrite.into_iter().collect(),
    })
}

#[derive(Debug, Default)]
struct ScriptClassRenameUpdate {
    rewrite: Option<AssetFileRewrite>,
    outcome: Option<ScriptClassRenameOutcome>,
}

#[derive(Debug)]
enum ScriptClassRenameOutcome {
    Rewritten {
        old_class: String,
        new_class: String,
    },
    Skipped {
        target_path: String,
        reason: String,
    },
}

fn prepare_script_class_rename(
    asset_id: acacia_core::AssetId,
    source_path: &str,
    target_path: &str,
    source_file: &Path,
    target_file: &Path,
) -> Result<ScriptClassRenameUpdate, EditorProjectError> {
    let Some(old_class) = csharp_source_stem(source_path) else {
        return Ok(ScriptClassRenameUpdate::default());
    };
    let Some(new_class) = csharp_source_stem(target_path) else {
        return Ok(ScriptClassRenameUpdate {
            rewrite: None,
            outcome: Some(ScriptClassRenameOutcome::Skipped {
                target_path: target_path.to_string(),
                reason: "the target file is not a C# source file".to_string(),
            }),
        });
    };
    if old_class == new_class {
        return Ok(ScriptClassRenameUpdate::default());
    }
    if normalize_script_class_name(old_class).is_err() {
        return Ok(ScriptClassRenameUpdate {
            rewrite: None,
            outcome: Some(ScriptClassRenameOutcome::Skipped {
                target_path: target_path.to_string(),
                reason: format!("the old file stem '{old_class}' is not a valid C# class name"),
            }),
        });
    }
    if normalize_script_class_name(new_class).is_err() {
        return Ok(ScriptClassRenameUpdate {
            rewrite: None,
            outcome: Some(ScriptClassRenameOutcome::Skipped {
                target_path: target_path.to_string(),
                reason: format!("the new file stem '{new_class}' is not a valid C# class name"),
            }),
        });
    }

    let before_bytes = std::fs::read(source_file)?;
    let Ok(text) = String::from_utf8(before_bytes.clone()) else {
        return Ok(ScriptClassRenameUpdate {
            rewrite: None,
            outcome: Some(ScriptClassRenameOutcome::Skipped {
                target_path: target_path.to_string(),
                reason: "the source file is not UTF-8".to_string(),
            }),
        });
    };
    let after_text = match plan_csharp_class_rename(&text, old_class, new_class) {
        CSharpClassRenamePlan::Rewrite { after_text } => after_text,
        CSharpClassRenamePlan::Skip { reason } => {
            return Ok(ScriptClassRenameUpdate {
                rewrite: None,
                outcome: Some(ScriptClassRenameOutcome::Skipped {
                    target_path: target_path.to_string(),
                    reason,
                }),
            });
        }
    };
    let after_bytes = after_text.into_bytes();
    Ok(ScriptClassRenameUpdate {
        rewrite: Some(AssetFileRewrite {
            file: target_file.to_path_buf(),
            reimport_file: target_file.to_path_buf(),
            asset_id,
            created: false,
            before_bytes,
            after_bytes,
        }),
        outcome: Some(ScriptClassRenameOutcome::Rewritten {
            old_class: old_class.to_string(),
            new_class: new_class.to_string(),
        }),
    })
}

fn report_script_rename_outcome(state: &mut EditorState, update: &ScriptClassRenameUpdate) {
    match &update.outcome {
        Some(ScriptClassRenameOutcome::Rewritten {
            old_class,
            new_class,
        }) => state.report_info(
            format!("Renamed C# class {old_class} to {new_class}."),
            "scripting",
        ),
        Some(ScriptClassRenameOutcome::Skipped {
            target_path,
            reason,
        }) => state.report_warn(
            format!(
                "Renamed script file to {target_path}, but left the C# class unchanged: {reason}."
            ),
            "scripting",
        ),
        None => {}
    }
}

fn is_csharp_source_move(source_path: &str, target_path: &str) -> bool {
    csharp_source_stem(source_path).is_some() || csharp_source_stem(target_path).is_some()
}

fn csharp_source_stem(path: &str) -> Option<&str> {
    let path = Path::new(path);
    (path.extension().and_then(|value| value.to_str()) == Some("cs"))
        .then(|| path.file_stem().and_then(|value| value.to_str()))
        .flatten()
}

enum CSharpClassRenamePlan {
    Rewrite { after_text: String },
    Skip { reason: String },
}

fn plan_csharp_class_rename(text: &str, old_class: &str, new_class: &str) -> CSharpClassRenamePlan {
    let tokens = csharp_identifier_tokens(text);
    let class_declarations = tokens
        .windows(2)
        .filter_map(|pair| (pair[0].text == "class").then_some(pair[1].clone()))
        .collect::<Vec<_>>();
    if class_declarations.len() != 1 {
        return CSharpClassRenamePlan::Skip {
            reason: format!(
                "expected exactly one class declaration, found {}",
                class_declarations.len()
            ),
        };
    }
    let class_token = &class_declarations[0];
    if class_token.text != old_class {
        return CSharpClassRenamePlan::Skip {
            reason: format!(
                "the class declaration is '{}', not the old file stem '{old_class}'",
                class_token.text
            ),
        };
    }
    let old_name_uses = tokens
        .iter()
        .filter(|token| token.text == old_class)
        .count();
    if old_name_uses != 1 {
        return CSharpClassRenamePlan::Skip {
            reason: format!(
                "the old class name appears {old_name_uses} times in code; rename it manually to avoid changing references or constructors"
            ),
        };
    }

    let mut after_text = text.to_string();
    after_text.replace_range(class_token.range.clone(), new_class);
    CSharpClassRenamePlan::Rewrite { after_text }
}

#[derive(Clone)]
struct CSharpIdentifierToken<'a> {
    text: &'a str,
    range: Range<usize>,
}

fn csharp_identifier_tokens(text: &str) -> Vec<CSharpIdentifierToken<'_>> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"//") {
            index = skip_line_comment(bytes, index + 2);
        } else if bytes[index..].starts_with(b"/*") {
            index = skip_block_comment(bytes, index + 2);
        } else if bytes[index..].starts_with(b"@\"") {
            index = skip_verbatim_string(bytes, index + 2);
        } else if bytes[index..].starts_with(b"\"\"\"") {
            index = skip_raw_string(bytes, index + 3);
        } else if bytes[index] == b'"' {
            index = skip_quoted_literal(bytes, index + 1, b'"');
        } else if bytes[index] == b'\'' {
            index = skip_quoted_literal(bytes, index + 1, b'\'');
        } else if is_csharp_identifier_start(bytes[index]) {
            let start = index;
            index += 1;
            while index < bytes.len() && is_csharp_identifier_continue(bytes[index]) {
                index += 1;
            }
            tokens.push(CSharpIdentifierToken {
                text: &text[start..index],
                range: start..index,
            });
        } else {
            index += 1;
        }
    }
    tokens
}

fn skip_line_comment(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && bytes[index] != b'\n' {
        index += 1;
    }
    index
}

fn skip_block_comment(bytes: &[u8], mut index: usize) -> usize {
    while index + 1 < bytes.len() && !bytes[index..].starts_with(b"*/") {
        index += 1;
    }
    (index + 2).min(bytes.len())
}

fn skip_verbatim_string(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() {
        if bytes[index..].starts_with(b"\"\"") {
            index += 2;
        } else if bytes[index] == b'"' {
            return index + 1;
        } else {
            index += 1;
        }
    }
    index
}

fn skip_raw_string(bytes: &[u8], mut index: usize) -> usize {
    while index + 2 < bytes.len() && !bytes[index..].starts_with(b"\"\"\"") {
        index += 1;
    }
    (index + 3).min(bytes.len())
}

fn skip_quoted_literal(bytes: &[u8], mut index: usize, delimiter: u8) -> usize {
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index = (index + 2).min(bytes.len());
        } else if bytes[index] == delimiter {
            return index + 1;
        } else {
            index += 1;
        }
    }
    index
}

fn is_csharp_identifier_start(value: u8) -> bool {
    value == b'_' || value.is_ascii_alphabetic()
}

fn is_csharp_identifier_continue(value: u8) -> bool {
    value == b'_' || value.is_ascii_alphanumeric()
}

pub fn set_project_asset_labels(
    state: &mut EditorState,
    asset_id: &str,
    labels: Vec<String>,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let registry = read_asset_registry(&registry_path)?;
    let id = parse_asset_id(asset_id)?;
    let mut entries = registry.all_entries().to_vec();
    let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else {
        return Err(EditorProjectError::AssetNotFound(asset_id.to_string()));
    };
    entry.labels = normalize_asset_labels(labels);
    let registry = registry_from_entries(entries)?;
    write_asset_registry(&registry_path, &registry)?;
    let _ = state.replace_assets_undoable(
        format!("Set labels for asset {asset_id}"),
        asset_entries_from_registry(&project_dir, &registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Updated labels for asset {asset_id}"), "assets");
    Ok(())
}

pub fn delete_project_asset(
    state: &mut EditorState,
    asset_id: &str,
) -> Result<(), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let registry = read_asset_registry(&registry_path)?;
    let id = parse_asset_id(asset_id)?;
    let mut entries = registry.all_entries().to_vec();
    let removed_entry = remove_asset_entries_for_delete(&mut entries, id, asset_id)?;

    if removed_entry.path == source_path_from_registry_path(&removed_entry.path) {
        if let Ok((_, asset_file)) =
            existing_project_relative_file(&project_dir, &removed_entry.path)
        {
            if asset_file.is_file() {
                std::fs::remove_file(asset_file)?;
            }
        }
    }

    let registry = registry_from_entries(entries)?;
    write_asset_registry(&registry_path, &registry)?;
    state.set_assets(asset_entries_from_registry(
        &project_dir,
        &registry,
        AssetLifecycleScan::Fast,
    )?);
    state.report_info(format!("Removed asset {asset_id}"), "assets");
    Ok(())
}

pub fn delete_project_asset_journaled(
    state: &mut EditorState,
    asset_id: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let registry_path = project_dir.join("assets.registry");
    let registry = read_asset_registry(&registry_path)?;
    let before_registry_toml = registry.to_toml()?;
    let id = parse_asset_id(asset_id)?;
    let mut entries = registry.all_entries().to_vec();
    let removed_entry = remove_asset_entries_for_delete(&mut entries, id, asset_id)?;

    let mut moves = Vec::new();
    if removed_entry.path == source_path_from_registry_path(&removed_entry.path) {
        if let Ok((_, asset_file)) =
            existing_project_relative_file(&project_dir, &removed_entry.path)
        {
            if asset_file.is_file() {
                let trash_file = editor_asset_trash_file(&project_dir, &removed_entry);
                moves.push(AssetFileMove {
                    from: asset_file,
                    to: trash_file,
                });
            }
        }
    }
    apply_asset_file_moves(moves.clone())?;

    let after_registry = registry_from_entries(entries)?;
    let after_registry_toml = after_registry.to_toml()?;
    write_asset_registry(&registry_path, &after_registry)?;
    let transaction_id = state.record_asset_filesystem_edit(
        format!("Delete asset {asset_id}"),
        asset_entries_from_registry(&project_dir, &after_registry, AssetLifecycleScan::Fast)?,
    );
    state.report_info(format!("Removed asset {asset_id}"), "assets");

    Ok(AssetFilesystemOperation {
        transaction_id,
        label: format!("Delete asset {asset_id}"),
        project_dir,
        before_registry_toml,
        after_registry_toml,
        moves,
        rewrites: Vec::new(),
    })
}
