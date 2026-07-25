use acacia_asset::{AssetRegistryError, ImporterCatalog, RegistryEntry};

use crate::state::InspectorField;

use super::EditorProjectError;

#[path = "import_settings/binding.rs"]
mod binding;
#[path = "import_settings/edit.rs"]
mod edit;
#[path = "import_settings/render.rs"]
mod render;
#[path = "import_settings/value.rs"]
mod value;

pub(super) use edit::set_project_importer_setting_journaled;

pub(super) fn inspector_fields(
    catalog: &ImporterCatalog,
    entry: &RegistryEntry,
) -> Result<Vec<InspectorField>, EditorProjectError> {
    let Some(binding) = binding::resolve_binding(catalog, entry)? else {
        return Ok(Vec::new());
    };
    render::render_import_settings(&binding)
        .map_err(|message| AssetRegistryError::Import(message).into())
}
