use std::path::Path;

#[cfg(feature = "editor-package-acacia-import-aseprite")]
use acacia_aseprite::AsepriteImportSettings;
use acacia_asset::PlatformProfile;
#[cfg(feature = "editor-package-acacia-audio")]
use acacia_import::audio_importer::AudioImportSettings;
use acacia_import_support::sprite_settings::SpriteImportSettings;

use crate::import_fields::{
    import_kind_for_extension, ImportFieldDescriptor, ImportKind, ImportSection,
};
use crate::state::{editor_kind_for_field, format_component_value, InspectorField};

use super::paths::{resolve_asset_source_file, source_path_from_registry_path};

/// If the registry entry resolves to a sprite/texture or audio source, build one
/// editable "Import" inspector row per import-settings descriptor, showing the
/// EFFECTIVE value (the importer default merged with the sidecar's explicit
/// values — `merge_from` semantics). The section group is "Import"
/// (deliberately NOT "Asset", which the shell auto-promotes); it shares the group
/// with the read-only "State" row. Any read/parse failure yields no extra rows.
pub(super) fn import_inspector_fields(
    project_dir: &Path,
    registry_path: &str,
) -> Vec<InspectorField> {
    let source_path = source_path_from_registry_path(registry_path);
    let extension = Path::new(&source_path)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    let Some(import_kind) = import_kind_for_extension(&extension) else {
        return Vec::new();
    };
    let descriptors = match import_kind {
        ImportKind::Sprite => crate::import_fields::sprite_import_fields(),
        #[cfg(feature = "editor-package-acacia-import-aseprite")]
        ImportKind::Aseprite => crate::import_fields::aseprite_import_fields(),
        #[cfg(feature = "editor-package-acacia-audio")]
        ImportKind::Audio => crate::import_fields::audio_import_fields(),
        #[cfg(not(feature = "editor-package-acacia-audio"))]
        ImportKind::Audio => return Vec::new(),
    };

    // The effective value of each field is read out of per-section tables built
    // from the resolved (defaults-merged) settings struct.
    let Some(section_tables) = effective_import_tables(project_dir, &source_path, import_kind)
    else {
        return Vec::new();
    };

    descriptors
        .iter()
        .map(|descriptor| import_inspector_field(descriptor, &section_tables))
        .collect()
}

/// Resolve the effective import settings for a source and serialize them back
/// into one `acacia_binary::Table` per [`ImportSection`], so each descriptor's effective
/// value can be read by key. Returns `None` if the source file cannot be located
/// or its sidecar cannot be parsed.
fn effective_import_tables(
    project_dir: &Path,
    source_path: &str,
    import_kind: ImportKind,
) -> Option<EffectiveImportTables> {
    let source_file = resolve_asset_source_file(project_dir, source_path)
        .ok()
        .flatten()?;
    match import_kind {
        ImportKind::Sprite => {
            // Resolve against the importer defaults via the real struct's
            // `merge_from`-based resolver, then serialize the merged sub-structs.
            let settings = SpriteImportSettings::load_for_source(&source_file)
                .ok()?
                .unwrap_or_default();
            let resolved = settings.resolve_for_profile(&PlatformProfile::default().name);
            let texture = acacia_binary::to_value(&resolved.texture)
                .ok()
                .and_then(|value| value.as_table().cloned())
                .unwrap_or_default();
            let sprite = acacia_binary::to_value(&resolved.sprite)
                .ok()
                .and_then(|value| value.as_table().cloned())
                .unwrap_or_default();
            Some(EffectiveImportTables {
                texture,
                sprite,
                audio_root: acacia_binary::Table::new(),
                #[cfg(feature = "editor-package-acacia-import-aseprite")]
                aseprite_root: acacia_binary::Table::new(),
            })
        }
        #[cfg(feature = "editor-package-acacia-import-aseprite")]
        ImportKind::Aseprite => {
            let settings = AsepriteImportSettings::load(&source_file).ok()?;
            let aseprite_root = acacia_binary::to_value(&settings)
                .ok()
                .and_then(|value| value.as_table().cloned())
                .unwrap_or_default();
            Some(EffectiveImportTables {
                texture: acacia_binary::Table::new(),
                sprite: acacia_binary::Table::new(),
                audio_root: acacia_binary::Table::new(),
                aseprite_root,
            })
        }
        #[cfg(feature = "editor-package-acacia-audio")]
        ImportKind::Audio => {
            let settings = load_audio_import_settings(&source_file)?;
            let audio_root = acacia_binary::to_value(&settings)
                .ok()
                .and_then(|value| value.as_table().cloned())
                .unwrap_or_default();
            Some(EffectiveImportTables {
                texture: acacia_binary::Table::new(),
                sprite: acacia_binary::Table::new(),
                audio_root,
                #[cfg(feature = "editor-package-acacia-import-aseprite")]
                aseprite_root: acacia_binary::Table::new(),
            })
        }
        #[cfg(not(feature = "editor-package-acacia-audio"))]
        ImportKind::Audio => None,
    }
}

/// Effective import settings serialized into one table per section, so each
/// descriptor's value can be looked up by key.
struct EffectiveImportTables {
    texture: acacia_binary::Table,
    sprite: acacia_binary::Table,
    audio_root: acacia_binary::Table,
    #[cfg(feature = "editor-package-acacia-import-aseprite")]
    aseprite_root: acacia_binary::Table,
}

impl EffectiveImportTables {
    fn table(&self, section: ImportSection) -> &acacia_binary::Table {
        match section {
            ImportSection::Texture => &self.texture,
            ImportSection::Sprite => &self.sprite,
            ImportSection::AudioRoot => &self.audio_root,
            #[cfg(feature = "editor-package-acacia-import-aseprite")]
            ImportSection::AsepriteRoot => &self.aseprite_root,
        }
    }
}

/// Read and parse an audio `.audioimport` sidecar next to `source_file`,
/// defaulting to an empty (all-inherited) settings struct when no sidecar is
/// present. Returns `None` only if the sidecar exists but cannot be parsed.
#[cfg(feature = "editor-package-acacia-audio")]
fn load_audio_import_settings(source_file: &Path) -> Option<AudioImportSettings> {
    let sidecar = acacia_import::audio_importer::audio_sidecar_path(source_file)?;
    if !sidecar.exists() {
        return Some(AudioImportSettings::default());
    }
    let text = std::fs::read_to_string(&sidecar).ok()?;
    toml::from_str(&text).ok()
}

/// Build one editable "Import" inspector row for `descriptor`, reading its
/// effective value (if set) out of the descriptor's section table. A field that
/// is `None`/inherited renders as an empty value.
fn import_inspector_field(
    descriptor: &ImportFieldDescriptor,
    tables: &EffectiveImportTables,
) -> InspectorField {
    let (editor_kind, enum_variants, _editable) = editor_kind_for_field(&descriptor.ty);
    let value = tables
        .table(descriptor.section)
        .get(descriptor.key)
        .map(|stored| format_component_value(&descriptor.ty, stored))
        .unwrap_or_default();
    InspectorField {
        group: "Import".to_string(),
        name: descriptor.label.to_string(),
        value,
        editable: true,
        field_key: descriptor.key.to_string(),
        component: String::new(),
        editor_kind: editor_kind.to_string(),
        enum_variants,
        option_values: Vec::new(),
        is_script: false,
        is_overridden: false,
        revert_value: None,
        array_index: -1,
        fixed_size: false,
        // Import-settings fields are never asset references.
        asset_type: None,
    }
}
