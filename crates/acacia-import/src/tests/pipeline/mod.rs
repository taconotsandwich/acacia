use acacia_asset::REGISTRY_SCHEMA as FIXTURE_REGISTRY_SCHEMA;

use acacia_import_core::copy_importer::CopyImporter;

include!("helpers.rs");
include!("fixtures.rs");
include!("dependency_fixtures.rs");
include!("importing.rs");
include!("asset_id_map.rs");
include!("source_hashes.rs");
include!("object_hashes.rs");
include!("registry_reconciliation.rs");
include!("evaluation.rs");
include!("actions.rs");
include!("state.rs");
include!("settings.rs");
include!("scheduling.rs");
include!("cache.rs");
include!("retry.rs");
include!("object_collection.rs");
include!("script_crates.rs");
