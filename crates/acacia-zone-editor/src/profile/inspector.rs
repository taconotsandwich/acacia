//! `AssetKindProvider`, `NewAssetProvider`, and journaled inspector edits for `ZoneProfile` assets.

use std::path::Path;

use acacia_asset::ProjectImportStore;
use acacia_core::SettingValueKind;
use acacia_core::{Asset, AssetId};
use acacia_editor::package::{AssetKindClaim, AssetKindProvider, InspectorActionProvider, NewAssetProvider};
use acacia_editor::presentation::inspector::InspectorRow;
use acacia_editor::project::asset_document::AssetDocument;
use acacia_editor::project::{
    AssetFilesystemOperation, EditorProjectError, OnImportFailure, import_project_asset, normalize_asset_stem,
    open_project_dir_from_state, source_path_from_registry_path, write_project_file_atomically,
};
use acacia_editor::session::{EditorCommandResult, EditorRefreshHint, EditorSession};
use acacia_editor::state::{EditorState, FieldHints, FieldRange, InspectorField};
use acacia_import::ProjectImportService;
use acacia_zone::ZoneProfile;

use crate::name_scope::{ZoneNameScopeProvider, diagnose_target, registered_providers, resolve_choices};

use super::document::{ProfileBlockView, ProfileFieldView, ZoneProfileDocument, clone_profile_document_bytes};
use super::schema::{ZoneSchemaCatalog, ZoneSchemaOrigin};

const ADD_OVERRIDE_KEY: &str = "zone.add_override";
const REMOVE_OVERRIDE_KEY: &str = "zone.remove_override";
const CLONE_PROFILE_KEY: &str = "zone.clone_profile";
const OVERRIDE_PREFIX: &str = "zone.override:";
const VALUE_PREFIX: &str = "zone.value:";

/// Claims `.acaciadata` files with `type = "acacia.zone.zoneprofile"` in the Inspector.
pub(crate) const ASSET_KIND: AssetKindProvider = AssetKindProvider {
    package: crate::PACKAGE,
    claim: AssetKindClaim::TypeHeader(is_zone_profile_type, set_profile_asset_field),
    inspector_fields: zone_profile_inspector_fields,
};

/// Registers "Zone Profile" creation in the Asset Browser under `"zone_profile"`.
pub(crate) const NEW_ASSET: NewAssetProvider = NewAssetProvider {
    package: crate::PACKAGE,
    kind: "zone_profile",
    create: create_zone_profile_command,
    create_route: None,
};

/// Handles explicit `"clone-zone-profile"` inspector actions.
pub(crate) const INSPECTOR_ACTIONS: InspectorActionProvider = InspectorActionProvider {
    package: crate::PACKAGE,
    action: act_on_zone_profile_row,
};

/// Returns whether a `.acaciadata` `type` header names a `ZoneProfile`.
pub fn is_zone_profile_type(type_header: &str) -> bool {
    type_header == ZoneProfile::TYPE_NAME
}

/// Builds inspector fields for a `ZoneProfile` `.acaciadata` asset.
pub fn inspector_fields_with_providers(
    project_dir: &Path,
    source_file: &Path,
    providers: &[ZoneNameScopeProvider],
) -> Vec<InspectorField> {
    let text = match std::fs::read_to_string(source_file) {
        Ok(text) => text,
        Err(error) => {
            return vec![InspectorField::new("Zone Profile", "Read Error", error.to_string())];
        }
    };
    let catalog = ZoneSchemaCatalog::discover(Some(project_dir));
    let document = match ZoneProfileDocument::parse(&text, &catalog) {
        Ok(doc) => doc,
        Err(error) => {
            return vec![InspectorField::new("Zone Profile", "Parse Error", error.to_string())];
        }
    };
    build_fields(&document, &catalog, Some(project_dir), providers)
}

pub(crate) fn build_fields(
    document: &ZoneProfileDocument,
    catalog: &ZoneSchemaCatalog,
    project_dir: Option<&Path>,
    providers: &[ZoneNameScopeProvider],
) -> Vec<InspectorField> {
    let mut rows = Vec::new();
    let counts = catalog.entries.values().fold([0usize; 3], |mut acc, entry| {
        match entry.origin {
            ZoneSchemaOrigin::Builtin => acc[0] += 1,
            ZoneSchemaOrigin::NativeProject => acc[1] += 1,
            ZoneSchemaOrigin::ManagedProject => acc[2] += 1,
        }
        acc
    });
    rows.push(InspectorField::new(
        "Zone Profile",
        "Discovered Schemas",
        format!(
            "{} total ({} built-in, {} native, {} managed)",
            catalog.entries.len(),
            counts[0],
            counts[1],
            counts[2]
        ),
    ));
    for diagnostic in &catalog.diagnostics {
        rows.push(InspectorField::new(
            "Zone Profile",
            "Schema Diagnostic",
            diagnostic.clone(),
        ));
    }

    let available_to_add: Vec<String> = catalog
        .type_names()
        .into_iter()
        .filter(|name| !document.blocks.iter().any(|block| block.type_name == *name))
        .map(str::to_string)
        .collect();
    if !available_to_add.is_empty() {
        let mut add_field =
            InspectorField::new("Zone Profile", "Add Override Block", "").editable_with_kind(ADD_OVERRIDE_KEY, "enum");
        add_field.enum_variants = available_to_add.clone();
        add_field.option_values = available_to_add;
        rows.push(add_field);
    }

    if !document.blocks.is_empty() {
        let removable: Vec<String> = document.blocks.iter().map(|b| b.type_name.clone()).collect();
        let mut remove_field = InspectorField::new("Zone Profile", "Remove Override Block", "")
            .editable_with_kind(REMOVE_OVERRIDE_KEY, "enum");
        remove_field.enum_variants = removable.clone();
        remove_field.option_values = removable;
        rows.push(remove_field);
    }

    rows.push(
        InspectorField::new("Zone Profile", "Clone Profile As", "").editable_with_kind(CLONE_PROFILE_KEY, "text"),
    );

    for block in &document.blocks {
        push_block_fields(&mut rows, block, project_dir, providers);
    }
    rows
}

fn push_block_fields(
    rows: &mut Vec<InspectorField>,
    block: &ProfileBlockView,
    project_dir: Option<&Path>,
    providers: &[ZoneNameScopeProvider],
) {
    if !block.known {
        let group = format!("Unresolved Override: {}", block.type_name);
        for diag in &block.diagnostics {
            rows.push(InspectorField::new(&group, "Unresolved Type", diag.clone()));
        }
        for field in &block.fields {
            rows.push(InspectorField::new(
                &group,
                &field.label,
                format!("{} (overrides={})", field.display_value, field.overrides),
            ));
        }
        return;
    }

    let group = format!("Override: {}", block.type_name);
    let resolve_summary = match (block.resolve_mode, block.owner.as_deref()) {
        (Some(mode), Some(owner)) => format!("{mode:?} ({owner})"),
        _ => "Unknown".to_string(),
    };
    rows.push(InspectorField::new(&group, "Resolve Mode", resolve_summary));
    if !block.unknown_fields.is_empty() {
        rows.push(InspectorField::new(
            &group,
            "Unknown Fields Diagnostic",
            block.unknown_fields.join(", "),
        ));
    }

    for field in &block.fields {
        push_known_field_rows(&mut *rows, &group, &block.type_name, field, project_dir, providers);
    }
}

fn push_known_field_rows(
    rows: &mut Vec<InspectorField>,
    group: &str,
    type_name: &str,
    field: &ProfileFieldView,
    project_dir: Option<&Path>,
    providers: &[ZoneNameScopeProvider],
) {
    let Some(schema) = &field.schema else {
        return;
    };
    let display_label = super::values::field_display_label(schema);

    let override_key = format!("{OVERRIDE_PREFIX}{type_name}:{}", field.name);
    let mut override_row = InspectorField::new(
        group,
        format!("{display_label} [Override]"),
        field.overrides.to_string(),
    )
    .editable_with_kind(&override_key, "bool");
    override_row.raw_value = field.overrides.to_string();
    rows.push(override_row);

    let value_key = format!("{VALUE_PREFIX}{type_name}:{}", field.name);
    let editor_kind = match schema.value_kind {
        SettingValueKind::Bool => "bool",
        SettingValueKind::I32 | SettingValueKind::U32 | SettingValueKind::F32 => "text",
        SettingValueKind::Vec2 => "vec2",
        SettingValueKind::Vec3 => "vec3",
        SettingValueKind::Vec4 => "vec4",
        SettingValueKind::Color => "color",
        SettingValueKind::Enum => "enum",
        SettingValueKind::AssetReference => "asset",
        SettingValueKind::NameReference => {
            if let Some(scope) = schema.name_scope.as_deref() {
                let (has_provider, _) = resolve_choices(providers, project_dir, scope);
                if has_provider { "enum" } else { "text" }
            } else {
                "text"
            }
        }
    };

    let mut value_row = InspectorField::new(group, display_label.clone(), &field.display_value)
        .editable_with_kind(&value_key, editor_kind);
    value_row.raw_value = field.raw_value.clone();
    value_row.is_overridden = field.overrides;

    if let Some(range) = schema.range
        && let (Some(min), Some(max)) = (range.min, range.max)
    {
        value_row.hints = FieldHints {
            range: Some(FieldRange {
                min,
                max,
                whole: matches!(schema.value_kind, SettingValueKind::I32 | SettingValueKind::U32),
            }),
            ..FieldHints::default()
        };
    }

    match schema.value_kind {
        SettingValueKind::Enum => {
            value_row.enum_variants = schema.enum_values.iter().map(|c| c.name.clone()).collect();
            value_row.option_values = schema.enum_values.iter().map(|c| c.name.clone()).collect();
            rows.push(value_row);
        }
        SettingValueKind::AssetReference => {
            value_row.asset_type = schema.asset_type.clone();
            rows.push(value_row);
        }
        SettingValueKind::NameReference => {
            if editor_kind == "enum"
                && let Some(scope) = schema.name_scope.as_deref()
            {
                let (_, choices) = resolve_choices(providers, project_dir, scope);
                value_row.enum_variants = choices.iter().map(|c| c.label.clone()).collect();
                value_row.option_values = choices.iter().map(|c| c.value.clone()).collect();
            }
            rows.push(value_row);
            let diagnostic = diagnose_target(
                providers,
                project_dir,
                schema.name_scope.as_deref(),
                &field.display_value,
            );
            if let Some(message) = diagnostic.message() {
                rows.push(InspectorField::new(
                    group,
                    format!("{display_label} [Diagnostic]"),
                    message,
                ));
            }
        }
        _ => rows.push(value_row),
    }

    if let Some(diag) = &field.diagnostic {
        rows.push(InspectorField::new(
            group,
            format!("{display_label} [Validation]"),
            diag.clone(),
        ));
    }
}

fn zone_profile_inspector_fields(project_dir: &Path, registry_path: &str, _kind: &str) -> Vec<InspectorField> {
    let source_path = source_path_from_registry_path(registry_path);
    if !source_path.ends_with(".acaciadata") {
        return Vec::new();
    }
    let full = project_dir.join(&source_path);
    let Ok(header) = acacia_asset::acaciadata::read_type_header(&full) else {
        return Vec::new();
    };
    if !is_zone_profile_type(&header) {
        return Vec::new();
    }
    inspector_fields_with_providers(project_dir, &full, registered_providers())
}

fn set_profile_asset_field(
    service: &ProjectImportService,
    state: &mut EditorState,
    document: AssetDocument,
    asset_id: &str,
    field_key: &str,
    value: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    if field_key == CLONE_PROFILE_KEY {
        drop(document);
        let project_dir = open_project_dir_from_state(state)?;
        let cloned = clone_zone_profile_asset(service, state, asset_id, value)?;
        let generation = ProjectImportStore::open_immutable(&project_dir)
            .ok()
            .and_then(|store| store.generation_sha256().cloned())
            .unwrap_or_else(|| acacia_asset::hash_bytes(&[]));
        let operation = AssetFilesystemOperation::unchanged(
            format!("Clone zone profile {asset_id} to {}", cloned.0),
            project_dir,
            generation,
        );
        return Ok(operation);
    }

    let project_dir = open_project_dir_from_state(state)?;
    let catalog = ZoneSchemaCatalog::discover(Some(&project_dir));
    let label = format!("Edit zone profile {asset_id}.{field_key}");
    document.rewrite(
        service,
        state,
        &label,
        "zone profile",
        OnImportFailure::Revert,
        |before| {
            let before_text = std::str::from_utf8(before).map_err(|_| EditorProjectError::InvalidDataFieldValue {
                field: field_key.to_string(),
                message: "zone profile is not valid UTF-8".into(),
            })?;
            let mut parsed = ZoneProfileDocument::parse(before_text, &catalog).map_err(|err| {
                EditorProjectError::InvalidDataFieldValue {
                    field: field_key.to_string(),
                    message: err.to_string(),
                }
            })?;

            let changed = apply_field_edit(&mut parsed, field_key, value, &catalog, &project_dir)?;
            Ok(changed.then(|| parsed.to_toml().into_bytes()))
        },
    )
}

fn apply_field_edit(
    parsed: &mut ZoneProfileDocument,
    field_key: &str,
    value: &str,
    catalog: &ZoneSchemaCatalog,
    project_dir: &Path,
) -> Result<bool, EditorProjectError> {
    let map_err = |err: super::document::ZoneProfileError| EditorProjectError::InvalidDataFieldValue {
        field: field_key.to_string(),
        message: err.to_string(),
    };
    if field_key == ADD_OVERRIDE_KEY {
        return parsed.add_override_block(value.trim(), catalog).map_err(map_err);
    }
    if field_key == REMOVE_OVERRIDE_KEY {
        return parsed.remove_override_block(value.trim(), catalog).map_err(map_err);
    }
    if let Some(rest) = field_key.strip_prefix(OVERRIDE_PREFIX)
        && let Some((type_name, field_name)) = split_type_and_field(rest)
    {
        let flag = parse_bool_flag(field_key, value)?;
        return parsed
            .set_field_override(type_name, field_name, flag, catalog)
            .map_err(map_err);
    }
    if let Some(rest) = field_key.strip_prefix(VALUE_PREFIX)
        && let Some((type_name, field_name)) = split_type_and_field(rest)
    {
        return parsed
            .set_field_value(type_name, field_name, value, catalog, Some(project_dir))
            .map_err(map_err);
    }
    Err(EditorProjectError::UnknownDataField {
        data_type: ZoneProfile::TYPE_NAME.to_string(),
        field: field_key.to_string(),
    })
}

fn split_type_and_field(rest: &str) -> Option<(&str, &str)> {
    rest.rsplit_once(':').filter(|(t, f)| !t.is_empty() && !f.is_empty())
}

fn parse_bool_flag(field: &str, raw: &str) -> Result<bool, EditorProjectError> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("true") {
        Ok(true)
    } else if trimmed.eq_ignore_ascii_case("false") {
        Ok(false)
    } else {
        Err(EditorProjectError::InvalidDataFieldValue {
            field: field.to_string(),
            message: format!("expected boolean override flag, got '{trimmed}'"),
        })
    }
}

/// Creates a new `ZoneProfile` `.acaciadata` asset under `assets/zones/<stem>.acaciadata`.
pub fn create_zone_profile_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    name: &str,
) -> Result<(String, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(name)?;
    let relative_path = format!("assets/zones/{stem}.acaciadata");
    let file_path = project_dir.join(&relative_path);
    if file_path.exists() {
        return Err(EditorProjectError::AssetPathExists(file_path.display().to_string()));
    }
    if let Some(parent) = file_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let content = format!("type = \"{}\"\n", ZoneProfile::TYPE_NAME);
    write_project_file_atomically(&file_path, content.as_bytes())?;
    let asset_id = match import_project_asset(service, state, &relative_path, false) {
        Ok(id) => id,
        Err(error) => {
            let _ = std::fs::remove_file(&file_path);
            return Err(error);
        }
    };
    state.report_info(format!("Created zone profile {stem}."), "assets");
    Ok((relative_path, asset_id))
}

/// Explicitly clones an authored `ZoneProfile` asset into a separate `.acaciadata` file.
pub fn clone_zone_profile_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    source_asset_id: &str,
    target_name: &str,
) -> Result<(String, AssetId), EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let stem = normalize_asset_stem(target_name)?;
    let before_bytes = {
        let source_doc = AssetDocument::open(state, source_asset_id)?;
        std::fs::read(source_doc.source_file())?
    };
    let catalog = ZoneSchemaCatalog::discover(Some(&project_dir));
    let cloned_bytes = clone_profile_document_bytes(&before_bytes, &catalog).map_err(|err| {
        EditorProjectError::InvalidDataFieldValue {
            field: CLONE_PROFILE_KEY.to_string(),
            message: err.to_string(),
        }
    })?;

    let relative_path = format!("assets/zones/{stem}.acaciadata");
    let target_path = project_dir.join(&relative_path);
    if target_path.exists() {
        return Err(EditorProjectError::AssetPathExists(target_path.display().to_string()));
    }
    if let Some(parent) = target_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_project_file_atomically(&target_path, &cloned_bytes)?;
    let new_id = match import_project_asset(service, state, &relative_path, false) {
        Ok(id) => id,
        Err(error) => {
            let _ = std::fs::remove_file(&target_path);
            return Err(error);
        }
    };
    state.report_info(format!("Cloned zone profile to {stem}."), "assets");
    Ok((relative_path, new_id))
}

fn create_zone_profile_command(session: &mut EditorSession, name: &str) -> (EditorCommandResult, Option<String>) {
    let mut cx = session.edit_context();
    match cx.project(|service, state| create_zone_profile_asset(service, state, name)) {
        Ok((path, _)) => (
            EditorCommandResult::succeeded(
                format!("Created zone profile {path}."),
                "assets",
                vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
            ),
            Some(path),
        ),
        Err(error) => (cx.report("Create zone profile failed", "assets", error), None),
    }
}

fn act_on_zone_profile_row(
    session: &mut EditorSession,
    row: &InspectorRow,
    action: &str,
) -> Option<EditorCommandResult> {
    if action != "clone-zone-profile" || row.field_key != CLONE_PROFILE_KEY {
        return None;
    }
    let snapshot = session.snapshot();
    if snapshot.selected_asset_id.is_empty() {
        return None;
    }
    let asset_id = snapshot.selected_asset_id.clone();
    let target_name = format!("{asset_id}_copy");
    let mut cx = session.edit_context();
    match cx.project(|service, state| clone_zone_profile_asset(service, state, &asset_id, &target_name)) {
        Ok((path, _)) => Some(EditorCommandResult::succeeded(
            format!("Cloned zone profile to {path}."),
            "assets",
            vec![EditorRefreshHint::Assets, EditorRefreshHint::Console],
        )),
        Err(error) => Some(cx.report("Clone zone profile failed", "assets", error)),
    }
}

#[cfg(test)]
#[path = "../tests/profile_inspector.rs"]
mod tests;
