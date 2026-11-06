use acacia_asset::AssetRegistryError;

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

pub(in crate::project) use binding::{ResolvedImporterBinding, resolve_validated_binding};
pub(super) use edit::set_project_importer_setting_journaled;

pub(super) fn inspector_fields(
    binding: Option<&ResolvedImporterBinding<'_>>,
) -> Result<Vec<InspectorField>, EditorProjectError> {
    let Some(binding) = binding else {
        return Ok(Vec::new());
    };
    render::render_import_settings(&binding.import_settings())
        .map_err(|message| AssetRegistryError::Import(message).into())
}
