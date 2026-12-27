use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use acacia_asset::{
    AssetKey, ImportAnalyzeRequest, ImportTarget, Importer, ImporterCatalog, ImporterCatalogEntry,
    ImporterImplementation, ImporterSettings,
};
use acacia_core::AssetId;
use acacia_import_core::ImporterRegistry;
use acacia_import_core::typed_data::{TypedDataImporter, TypedDataImporters};

struct TestCatalogRegistry {
    entries: Vec<ImporterCatalogEntry>,
    typed: TypedDataImporters,
    acaciadata: Option<crate::acaciadata_importer::AcaciaDataImporter>,
}

impl TestCatalogRegistry {
    fn new() -> Self {
        Self {
            entries: Vec::new(),
            typed: TypedDataImporters::reserved(),
            acaciadata: None,
        }
    }

    fn catalog(&self) -> ImporterCatalog {
        ImporterCatalog::new(self.entries.clone()).expect("distinct importer extension ownership")
    }
}

impl ImporterRegistry for TestCatalogRegistry {
    fn register_builtin(&mut self, importer: impl Importer) {
        let entry = ImporterCatalogEntry::from_importer(&importer, ImporterImplementation::BuiltIn, "test-engine")
            .expect("declare builtin importer");
        let is_acaciadata = entry.metadata().id == "acaciadata";
        self.entries.push(entry);
        if is_acaciadata {
            let any: Box<dyn std::any::Any> = Box::new(importer);
            if let Ok(typed_importer) = any.downcast::<crate::acaciadata_importer::AcaciaDataImporter>() {
                self.acaciadata = Some(*typed_importer);
            }
        }
    }

    fn register_typed_data(&mut self, importer: Arc<dyn TypedDataImporter>) {
        self.typed.insert(importer);
    }

    fn take_typed_data_importers(&mut self) -> TypedDataImporters {
        std::mem::replace(&mut self.typed, TypedDataImporters::reserved())
    }
}

#[test]
fn spine_importer_registers_only_when_spine_package_is_enabled_and_preserves_json_copy() {
    let mut enabled = TestCatalogRegistry::new();
    super::super::register_enabled_importers(&mut enabled, |package| {
        matches!(package, "acacia-animation2d" | "acacia-import-spine")
    });
    let enabled_catalog = enabled.catalog();
    assert_eq!(
        enabled_catalog
            .default_binding_for_source(Path::new("hero.spine-json"))
            .expect("spine-json binding when acacia-import-spine is enabled")
            .importer_id(),
        "spine"
    );
    assert_eq!(
        enabled_catalog
            .default_binding_for_source(Path::new("hero.skel"))
            .expect("skel binding when acacia-import-spine is enabled")
            .importer_id(),
        "spine"
    );
    assert_eq!(
        enabled_catalog
            .default_binding_for_source(Path::new("config.json"))
            .expect("generic json stays owned by CopyImporter")
            .importer_id(),
        "copy"
    );

    let mut spine_disabled = TestCatalogRegistry::new();
    super::super::register_enabled_importers(&mut spine_disabled, |package| package == "acacia-animation2d");
    let disabled_catalog = spine_disabled.catalog();
    assert!(
        disabled_catalog
            .default_binding_for_source(Path::new("hero.spine-json"))
            .is_err(),
        "spine-json must be unbound when acacia-import-spine is disabled"
    );
    assert!(
        disabled_catalog
            .default_binding_for_source(Path::new("hero.skel"))
            .is_err(),
        "skel must be unbound when acacia-import-spine is disabled"
    );
}

#[test]
fn skeleton2d_typed_data_requires_animation2d_package_and_imports_when_enabled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().canonicalize().expect("canonicalize");
    let source = root.join("hero.acaciadata");
    fs::write(
        &source,
        r#"
type = "acacia.animation2d.skeleton2d"
schema = "acacia.skeleton_2d"
name = "hero"

[[bones]]
name = "root"
length = 0.0
"#,
    )
    .expect("write skeleton2d source");
    let key = AssetKey::project("assets/hero.acaciadata").expect("asset key");
    let id = AssetId::new();
    let request = ImportAnalyzeRequest::new(
        id,
        key.clone(),
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(key, id)]),
    )
    .expect("analyze request");

    let mut disabled = TestCatalogRegistry::new();
    super::super::register_enabled_importers(&mut disabled, |_| false);
    let disabled_importer = disabled.acaciadata.expect("acaciadata importer");
    let disabled_analysis = disabled_importer.analyze(&request).expect("reserved analyze");
    let out_dir = root.join("cache_disabled");
    let disabled_exec =
        acacia_import_test_support::test_execute_request(&disabled_importer, &request, &disabled_analysis, &out_dir);
    let err = disabled_importer
        .execute(&disabled_exec, &mut ())
        .expect_err("skeleton2d must reject when acacia-animation2d is disabled")
        .to_string();
    assert!(err.contains("requires engine package acacia-animation2d"), "{err}");

    let mut enabled = TestCatalogRegistry::new();
    super::super::register_enabled_importers(&mut enabled, |package| package == "acacia-animation2d");
    let enabled_importer = enabled.acaciadata.expect("acaciadata importer");
    let enabled_analysis = enabled_importer.analyze(&request).expect("enabled analyze");
    let out_dir_enabled = root.join("cache_enabled");
    let enabled_exec = acacia_import_test_support::test_execute_request(
        &enabled_importer,
        &request,
        &enabled_analysis,
        &out_dir_enabled,
    );
    let result = enabled_importer
        .execute(&enabled_exec, &mut ())
        .expect("skeleton2d imports when acacia-animation2d is enabled");
    assert_eq!(result.outputs.len(), 1);
}
