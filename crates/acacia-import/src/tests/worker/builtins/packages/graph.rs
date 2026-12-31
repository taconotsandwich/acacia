use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;

use acacia_asset::{AssetKey, ImportAnalyzeRequest, ImportTarget, Importer};
use acacia_core::AssetId;
use acacia_import_core::ImporterRegistry;
use acacia_import_core::typed_data::{TypedDataImporter, TypedDataImporters};

use crate::acaciadata_importer::AcaciaDataImporter;

use super::{PACKAGE_GRAPH, PACKAGE_RENDER, PACKAGE_RENDER3D, register_graph_importers};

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
fn the_shader_graph_compiler_needs_the_graph_and_the_3d_rendering_package() {
    let dir = tempfile::tempdir().expect("tempdir");
    let assets = dir.path().join("assets");
    fs::create_dir(&assets).expect("create assets");
    let source = assets.join("shader.acaciadata");
    fs::write(&source, include_bytes!("shader_graph.acaciadata")).expect("write shader graph");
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

    for enabled_packages in [[PACKAGE_RENDER, PACKAGE_RENDER3D], [PACKAGE_RENDER, PACKAGE_GRAPH]] {
        let mut disabled = TestTypedRegistry {
            typed: TypedDataImporters::reserved(),
        };
        register_graph_importers(&mut disabled, |package| enabled_packages.contains(&package));
        let disabled_error = AcaciaDataImporter::new(disabled.take_typed_data_importers())
            .analyze(&request)
            .expect_err("the shader compiler stays unregistered without both packages")
            .to_string();
        assert!(
            disabled_error.contains("no Graph compiler is registered"),
            "{enabled_packages:?}: {disabled_error}"
        );
    }

    let mut enabled = TestTypedRegistry {
        typed: TypedDataImporters::reserved(),
    };
    register_graph_importers(&mut enabled, |package| {
        matches!(package, PACKAGE_GRAPH | PACKAGE_RENDER3D)
    });
    let enabled_importer = AcaciaDataImporter::new(enabled.take_typed_data_importers());
    let enabled_error = enabled_importer
        .analyze(&request)
        .expect_err("minimal graph hits shader lowering once shader compiler is registered")
        .to_string();
    assert!(enabled_error.contains("shader.output_missing"), "{enabled_error}");
}
