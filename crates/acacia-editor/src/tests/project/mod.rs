#[path = "../../../../acacia-engine-packages/src/tests/managed/test_fixture.rs"]
pub(super) mod managed_engine_test_fixture;

include!("store_fixtures.rs");
include!("setup.rs");
include!("facade_structure.rs");
include!("assets_a.rs");
include!("assets_descriptors.rs");
include!("assets_b.rs");
include!("assets_c.rs");
include!("imports.rs");
include!("import_diagnostics.rs");
include!("imports_script_rename.rs");
include!("authoring_a.rs");
include!("authoring_b.rs");
include!("timeline.rs");
include!("timeline_sampling.rs");
include!("timeline_import_history.rs");
include!("rendering.rs");
include!("package_data.rs");
include!("data_references.rs");
include!("data_collections.rs");
include!("settings_collections.rs");
include!("components.rs");
include!("import_settings.rs");
include!("aseprite_import.rs");
include!("lifecycle.rs");
include!("dotnet_tools.rs");
mod import_refresh;
mod managed_importers;
#[cfg(feature = "editor-package-acacia-ui")]
include!("ui_document_css.rs");
#[cfg(feature = "editor-package-acacia-ui")]
include!("ui_document_composition.rs");
include!("project_root.rs");
include!("managed_sdk.rs");
include!("final.rs");
