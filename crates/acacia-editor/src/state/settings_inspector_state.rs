use std::path::{Path, PathBuf};

use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsScope};

use super::EditorState;
use super::FieldHints;
use super::inspector::{InspectorField, InspectorSection, SectionKind, group_fields_into_sections};
use super::value_format::{format_settings_value, read_settings_file, settings_csv_slots};
use crate::settings_fields::SettingsPage;

impl EditorState {
    pub(super) fn camera_renderer_defaults(&self) -> std::collections::HashMap<String, String> {
        let table = self
            .settings_file(SettingsScope::Project, "render_pipeline")
            .and_then(|path| read_settings_file(&path));
        [
            ("Camera2D", "default_camera2d_renderer"),
            ("Camera3D", "default_camera3d_renderer"),
        ]
        .into_iter()
        .map(|(camera, key)| {
            (
                camera.to_string(),
                table
                    .as_ref()
                    .and_then(|table| table.get(key))
                    .and_then(acacia_binary::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
    }

    /// Install the settings pages the loaded plugins declare. The settings
    /// target lists them in path order after the categories. The open page
    /// stays open while a page is still declared at its path.
    pub fn set_settings_pages(&mut self, mut pages: Vec<SettingsPage>) {
        pages.sort_by(|left, right| left.path.cmp(&right.path));
        self.settings_pages = pages;
        if self.settings_page().is_none() {
            self.settings_page = None;
        }
    }

    pub fn settings_pages(&self) -> &[SettingsPage] {
        &self.settings_pages
    }

    /// The settings page the user opened, whether or not the Inspector shows
    /// the settings now.
    pub fn settings_page(&self) -> Option<&SettingsPage> {
        let path = self.settings_page.as_deref()?;
        self.settings_pages.iter().find(|page| page.path == path)
    }

    /// Open the settings page whose header has `fold_key`, or leave it when
    /// it is the open one. False when no page has that fold key.
    pub(super) fn toggle_settings_page(&mut self, fold_key: &str) -> bool {
        let Some(page) = self
            .settings_pages
            .iter()
            .find(|page| page.fold_key() == fold_key)
        else {
            return false;
        };
        self.settings_page = if self.settings_page.as_ref() == Some(&page.path) {
            None
        } else {
            Some(page.path.clone())
        };
        true
    }

    /// The value the project-settings row `field_key` shows, as
    /// `<category>/<field>`; `None` when no settings field has that key.
    pub fn project_setting(&self, field_key: &str) -> Option<String> {
        self.settings_inspector_fields()
            .into_iter()
            .find(|field| field.field_key == field_key)
            .map(|field| field.value)
    }

    /// Set the current user's editor directories, which hold user-scope
    /// settings.
    pub fn set_user_paths(&mut self, paths: Option<acacia_paths::AcaciaPaths>) {
        self.user_paths = paths;
    }

    pub fn user_paths(&self) -> Option<&acacia_paths::AcaciaPaths> {
        self.user_paths.as_ref()
    }

    /// The file that stores the open project's `key` settings of `scope`.
    /// User settings live outside the project, in the user's settings
    /// directory for this project, so they are neither shared nor committed.
    /// `None` without an open project, or for user settings without user
    /// directories.
    pub(crate) fn settings_file(&self, scope: SettingsScope, key: &str) -> Option<PathBuf> {
        let project_dir = Path::new(&self.project_path);
        if project_dir.as_os_str().is_empty() {
            return None;
        }
        scope.file(project_dir, self.user_paths.as_ref(), key)
    }

    /// The project-settings target's sections: one per category, then a
    /// header per declared settings page under its path.
    pub(super) fn settings_inspector_sections(&self) -> Vec<InspectorSection> {
        let mut sections =
            group_fields_into_sections(self.settings_inspector_fields(), &self.collapsed_sections);
        sections.extend(self.settings_pages.iter().map(|page| {
            let fold_key = page.fold_key();
            InspectorSection {
                title: page.path.clone(),
                component: String::new(),
                collapsed: self.settings_page.as_ref() != Some(&page.path),
                fold_key,
                kind: SectionKind::Intrinsic,
                fields: Vec::new(),
                is_modified: false,
                is_removable: false,
                enabled: true,
                enableable: false,
                icon: None,
                help_url: None,
                collapsed_foldouts: Vec::new(),
            }
        }));
        sections
    }

    /// Whether a project-settings `section` matches the settings search
    /// `query`, ignoring case: by its title, a row's label, or for a settings
    /// page one of its keywords.
    pub fn settings_section_matches(&self, section: &InspectorSection, query: &str) -> bool {
        let lowered = query.to_lowercase();
        section.title.to_lowercase().contains(&lowered)
            || section
                .fields
                .iter()
                .any(|field| field.name.to_lowercase().contains(&lowered))
            || self
                .settings_pages
                .iter()
                .any(|page| page.fold_key() == section.fold_key && page.matches(query))
    }

    /// Build the inspector rows for the project-settings target: one section per
    /// injected settings category (group label = the category's display name),
    /// one editable row per schema field. Values come from the category's
    /// settings file ([`Self::settings_file`]), falling back to an empty value
    /// when the file or key is absent (the schema carries no defaults). Fixed-size
    /// CSV array fields (e.g. the 32 layer-name slots) expand into one indexed
    /// row per slot.
    pub(super) fn settings_inspector_fields(&self) -> Vec<InspectorField> {
        use crate::settings_fields::{
            asset_type_for_settings_field, editor_kind_for_settings_field, indexed_csv_len,
            indexed_field_key, indexed_label, qualified_field_key,
        };

        let project_dir = Path::new(&self.project_path);
        let mut fields = Vec::new();

        for category in &self.settings_categories {
            let table = self
                .settings_file(category.scope, &category.key)
                .and_then(|path| read_settings_file(&path));
            if category.key == "collision" {
                let presets = table
                    .as_ref()
                    .and_then(|table| table.get("presets"))
                    .and_then(acacia_binary::Value::as_table);
                for (index, (name, filter)) in presets.into_iter().flatten().enumerate() {
                    let mut row = InspectorField::new("Collision Presets", "Name", name);
                    row.field_key = format!("collision/presets[{index}].name");
                    row.editor_kind = "text".to_string();
                    row.editable = true;
                    fields.push(row);
                    for key in ["membership", "mask"] {
                        let mut row = InspectorField::new(
                            "Collision Presets",
                            format!("{name} {key}"),
                            filter
                                .get(key)
                                .map(format_settings_value)
                                .unwrap_or_default(),
                        );
                        row.field_key = format!("collision/presets[{index}].{key}");
                        row.editor_kind = "flags".to_string();
                        row.editable = true;
                        let mut descriptor = acacia_api_desc::field_descriptor!(
                            "mask",
                            "Mask",
                            acacia_api_desc::FieldType::U32
                        );
                        descriptor
                            .attributes
                            .push(acacia_api_desc::FieldAttribute::marker("PhysicsLayers"));
                        row.enum_variants = super::resolve_layer_names(project_dir, &descriptor);
                        fields.push(row);
                    }
                }
                let count = presets.map_or(0, |presets| presets.len());
                let mut row = InspectorField::new("Collision Presets", "Add Preset", "");
                row.field_key = format!("collision/presets[{count}].name");
                row.editor_kind = "text".to_string();
                row.editable = true;
                fields.push(row);
            }
            if category.key == "input" {
                let source = self
                    .settings_file(category.scope, &category.key)
                    .and_then(|path| std::fs::read_to_string(path).ok())
                    .unwrap_or_default();
                fields.extend(control_scheme_fields(&source));
            }
            for section in &category.schema.sections {
                for field in &section.fields {
                    let (editor_kind, enum_variants, _editable) =
                        editor_kind_for_settings_field(&field.field_type, &field.variants);
                    let asset_type = asset_type_for_settings_field(&field.field_type);

                    if category.key == "tags" && field.key == "tags" {
                        let values = table
                            .as_ref()
                            .and_then(|table| table.get("tags"))
                            .and_then(acacia_binary::Value::as_array);
                        for (index, value) in values
                            .into_iter()
                            .flatten()
                            .map(|value| value.as_str().unwrap_or_default())
                            .chain(std::iter::once(""))
                            .enumerate()
                        {
                            let mut row = InspectorField::new(
                                &category.label,
                                if value.is_empty() { "Add Tag" } else { "Tag" },
                                value,
                            );
                            row.field_key = format!("tags/tags[{index}]");
                            row.editor_kind = "text".to_string();
                            row.editable = true;
                            fields.push(row);
                        }
                        continue;
                    }

                    if let Some(len) = indexed_csv_len(&category.key, &field.key) {
                        let slots = settings_csv_slots(table.as_ref(), &field.key, len);
                        for (index, slot_value) in slots.into_iter().enumerate() {
                            fields.push(InspectorField {
                                group: category.label.clone(),
                                name: indexed_label(&field.label, index),
                                value: slot_value,
                                raw_value: String::new(),
                                editable: true,
                                field_key: qualified_field_key(
                                    &category.key,
                                    &indexed_field_key(&field.key, index),
                                ),
                                // The category lives in `field_key`; `component`
                                // stays empty so the row groups as a plain
                                // (non-removable) settings section, not a
                                // removable component.
                                component: String::new(),
                                editor_kind: editor_kind.to_string(),
                                enum_variants: enum_variants.clone(),
                                option_values: Vec::new(),
                                is_script: false,
                                is_overridden: false,
                                revert_value: None,
                                array_index: index as i32,
                                // A fixed-size slot array (e.g. the 32 layer-name
                                // slots): the index *is* the layer number, so the
                                // row renders its indexed value widget but no
                                // move/remove structure strip.
                                fixed_size: true,
                                asset_type: asset_type.clone(),
                                hints: FieldHints::default(),
                            });
                        }
                        continue;
                    }

                    if matches!(
                        field.field_type,
                        SettingsFieldType::List { .. } | SettingsFieldType::Record { .. }
                    ) {
                        settings_collection_rows(
                            &mut fields,
                            &category.label,
                            &qualified_field_key(&category.key, &field.key),
                            &field.label,
                            field,
                            table.as_ref().and_then(|table| table.get(&field.key)),
                            &[],
                        );
                        continue;
                    }

                    let value = table
                        .as_ref()
                        .and_then(|table| table.get(&field.key))
                        .map(format_settings_value)
                        .or_else(|| {
                            crate::editor_preferences::default_value(&category.key, &field.key)
                        })
                        .unwrap_or_default();
                    fields.push(InspectorField {
                        group: category.label.clone(),
                        name: field.label.clone(),
                        value,
                        raw_value: String::new(),
                        editable: true,
                        field_key: qualified_field_key(&category.key, &field.key),
                        component: String::new(),
                        editor_kind: editor_kind.to_string(),
                        enum_variants,
                        option_values: Vec::new(),
                        is_script: false,
                        is_overridden: false,
                        revert_value: None,
                        array_index: -1,
                        fixed_size: false,
                        asset_type,
                        hints: FieldHints::default(),
                    });
                }
            }
        }

        fields
    }
}

/// The rows of the control schemes the input settings `source` declares, in
/// declaration order, then the row that adds one.
fn control_scheme_fields(source: &str) -> Vec<InspectorField> {
    let schemes = crate::project::declared_control_schemes(source);
    let row = |index: usize, name: String, key: &str, value: String, kind: &str| {
        let mut row = InspectorField::new("Control Schemes", name, value);
        row.field_key = format!("input/schemes[{index}].{key}");
        row.editor_kind = kind.to_string();
        row.editable = true;
        row
    };
    let mut fields = Vec::new();
    for (index, scheme) in schemes.iter().enumerate() {
        let name = &scheme.name;
        fields.push(row(index, "Name".into(), "name", name.clone(), "text"));
        fields.push(row(
            index,
            format!("{name} Requires"),
            "requires",
            scheme.requires.join(", "),
            "text",
        ));
        fields.push(row(
            index,
            format!("{name} Default"),
            "default",
            scheme.default.to_string(),
            "bool",
        ));
        fields.push(row(
            index,
            format!("{name} Position"),
            "position",
            index.to_string(),
            "text",
        ));
    }
    fields.push(row(
        schemes.len(),
        "Add Scheme".into(),
        "name",
        String::new(),
        "text",
    ));
    fields
}

/// The rows of the settings value `stored` at the qualified key `path`,
/// defined by `field`, labelled `label` and sitting in the foldouts
/// `foldout`: the rows of each field of a record, and for a list a header row
/// holding its element count followed by each element's rows. A record
/// element opens its own foldout, which starts with the element's row so it
/// can move or be removed.
fn settings_collection_rows(
    rows: &mut Vec<InspectorField>,
    group: &str,
    path: &str,
    label: &str,
    field: &SettingsFieldDef,
    stored: Option<&acacia_binary::Value>,
    foldout: &[String],
) {
    match &field.field_type {
        SettingsFieldType::Record { fields } => {
            for child in fields {
                settings_collection_rows(
                    rows,
                    group,
                    &format!("{path}.{}", child.key),
                    &child.label,
                    child,
                    stored.and_then(|stored| stored.get(&child.key)),
                    foldout,
                );
            }
        }
        SettingsFieldType::List { element } => {
            let elements = stored.and_then(acacia_binary::Value::as_array);
            let mut header = settings_row(group, label, path, foldout);
            header.value = elements.map_or(0, Vec::len).to_string();
            header.editor_kind = "array-header".to_string();
            header.editable = true;
            rows.push(header);
            for (index, item) in elements.into_iter().flatten().enumerate() {
                let element_path = format!("{path}[{index}]");
                let mut element_foldout = foldout.to_vec();
                if let SettingsFieldType::Record { .. } = element.field_type {
                    element_foldout.push(format!("{label} [{index}]"));
                }
                let mut row = settings_row(
                    group,
                    &format!("[{index}]"),
                    &element_path,
                    &element_foldout,
                );
                row.array_index = index as i32;
                row.editable = true;
                if let SettingsFieldType::Record { .. } = element.field_type {
                    rows.push(row);
                    settings_collection_rows(
                        rows,
                        group,
                        &element_path,
                        label,
                        element,
                        Some(item),
                        &element_foldout,
                    );
                } else {
                    set_settings_value(&mut row, element, Some(item));
                    rows.push(row);
                }
            }
        }
        _ => {
            let mut row = settings_row(group, label, path, foldout);
            set_settings_value(&mut row, field, stored);
            row.editable = true;
            rows.push(row);
        }
    }
}

fn settings_row(group: &str, label: &str, path: &str, foldout: &[String]) -> InspectorField {
    let mut row = InspectorField::new(group, label, "");
    row.field_key = path.to_string();
    row.hints.foldout = foldout.to_vec();
    row
}

/// `row` showing the value `stored` of the settings `field` in its widget.
fn set_settings_value(
    row: &mut InspectorField,
    field: &SettingsFieldDef,
    stored: Option<&acacia_binary::Value>,
) {
    let (editor_kind, enum_variants, _) =
        crate::settings_fields::editor_kind_for_settings_field(&field.field_type, &field.variants);
    row.value = stored.map(format_settings_value).unwrap_or_default();
    row.editor_kind = editor_kind.to_string();
    row.enum_variants = enum_variants;
    row.asset_type = crate::settings_fields::asset_type_for_settings_field(&field.field_type);
}
