use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use acacia_asset::{AssetKey, ImportAnalyzeRequest, ImportTarget, Importer};
use acacia_core::AssetId;
use acacia_import_core::ImporterRegistry;
use acacia_import_core::typed_data::{TypedDataImporter, TypedDataImporters};

use crate::acaciadata_importer::AcaciaDataImporter;

use super::{PACKAGE_GRAPH, PACKAGE_RENDER, register_graph_importers};

struct TestTypedRegistry {
    typed: TypedDataImporters,
}

impl ImporterRegistry for TestTypedRegistry {
    fn register_builtin(&mut self, _importer: impl Importer) {}

    fn register_typed_data(&mut self, importer: Arc<dyn TypedDataImporter>) {
        self.typed.insert(importer);
    }

    fn take_typed_data_importers(&mut self) -> TypedDataImporters {
        std::mem::take(&mut self.typed)
    }
}

#[test]
fn register_graph_importers_enables_domain_compilers_only_when_graph_package_is_enabled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let assets = dir.path().join("assets");
    fs::create_dir(&assets).expect("create assets");
    let source = assets.join("shader.acaciadata");
    fs::write(
        &source,
        "type = \"Graph\"\nschema = \"acacia.graph.v1\"\nformat_version = 1\n\
         graph_id = \"11111111-1111-4111-8111-111111111111\"\ndomain = \"acacia.shader\"\n\
         domain_version = 1\n",
    )
    .expect("write shader graph");
    let source_key = AssetKey::project("assets/shader.acaciadata").unwrap();
    let asset_id = AssetId::new();
    let request = ImportAnalyzeRequest::new(
        asset_id,
        source_key.clone(),
        source.to_string_lossy(),
        assets.to_string_lossy(),
        acacia_asset::ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(source_key, asset_id)]),
    )
    .unwrap();

    let mut disabled = TestTypedRegistry {
        typed: TypedDataImporters::reserved(),
    };
    register_graph_importers(&mut disabled, |package| package == PACKAGE_RENDER);
    let disabled_importer = AcaciaDataImporter::new(disabled.take_typed_data_importers());
    let disabled_error = disabled_importer
        .analyze(&request)
        .expect_err("shader compiler stays unregistered when acacia-graph package is disabled")
        .to_string();
    assert!(
        disabled_error.contains("no Graph compiler is registered"),
        "{disabled_error}"
    );

    let mut enabled = TestTypedRegistry {
        typed: TypedDataImporters::reserved(),
    };
    register_graph_importers(&mut enabled, |package| {
        matches!(package, PACKAGE_GRAPH | PACKAGE_RENDER)
    });
    let enabled_importer = AcaciaDataImporter::new(enabled.take_typed_data_importers());
    let enabled_error = enabled_importer
        .analyze(&request)
        .expect_err("minimal graph hits shader lowering once shader compiler is registered")
        .to_string();
    assert!(enabled_error.contains("shader.output_missing"), "{enabled_error}");
}
