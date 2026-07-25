use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer,
    ImporterImplementation, ImporterMetadata,
};

use super::{ImporterCatalogError, ImporterRegistry, ImporterResolutionError};

struct CatalogImporter {
    id: &'static str,
    algorithm_version: &'static str,
    package: &'static str,
    extensions: &'static [&'static str],
}

impl CatalogImporter {
    const fn new(id: &'static str, extensions: &'static [&'static str]) -> Self {
        Self {
            id,
            algorithm_version: "catalog-test",
            package: "acacia-core",
            extensions,
        }
    }

    const fn with_algorithm_version(mut self, algorithm_version: &'static str) -> Self {
        self.algorithm_version = algorithm_version;
        self
    }

    const fn with_package(mut self, package: &'static str) -> Self {
        self.package = package;
        self
    }
}

impl Importer for CatalogImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            self.id,
            self.algorithm_version,
            self.package,
            self.extensions.iter().copied(),
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        Ok(acacia_asset::ImportAnalysis::new(
            self.metadata().algorithm_version,
        )?)
    }

    fn execute(&self, _ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        panic!("catalog tests never execute importers")
    }
}

#[test]
fn registration_normalizes_extensions_at_the_catalog_boundary() {
    let mut registry = ImporterRegistry::new("acacia-test-engine").unwrap();
    registry
        .register(
            CatalogImporter::new("image", &["PNG", "JpG"]),
            ImporterImplementation::BuiltIn,
        )
        .expect("register image importer");

    assert_eq!(
        registry
            .resolve(Path::new("photo.PnG"))
            .unwrap()
            .metadata()
            .id,
        "image"
    );
    assert_eq!(
        registry.catalog().importers()[0].metadata().extensions,
        vec!["jpg".to_string(), "png".to_string()]
    );
    let metadata = registry.catalog().importers()[0].metadata();
    assert_eq!(metadata.algorithm_version, "catalog-test");
    assert_eq!(metadata.package, "acacia-core");
    assert_eq!(metadata.stage, ImportStage::Source);
}

#[test]
fn duplicate_extension_ownership_is_rejected_atomically() {
    let mut registry = ImporterRegistry::new("acacia-test-engine").unwrap();
    registry
        .register(
            CatalogImporter::new("first", &["PNG"]),
            ImporterImplementation::BuiltIn,
        )
        .expect("register first importer");

    assert_eq!(
        registry.register(
            CatalogImporter::new("second", &["png"]),
            ImporterImplementation::BuiltIn,
        ),
        Err(ImporterCatalogError::DuplicateExtensionOwner {
            extension: "png".to_string(),
            owner_id: "first".to_string(),
            contender_id: "second".to_string(),
        })
    );
    assert_eq!(registry.catalog().importers().len(), 1);
    assert_eq!(
        registry.resolve_extension("png").unwrap().metadata().id,
        "first"
    );
    assert_eq!(
        registry.resolve_by_id("second").err(),
        Some(ImporterResolutionError::UnknownImporterId {
            id: "second".to_string()
        })
    );
}

#[test]
fn duplicate_importer_ids_are_rejected_atomically() {
    let mut registry = ImporterRegistry::new("acacia-test-engine").unwrap();
    registry
        .register(
            CatalogImporter::new("shared", &["first"]),
            ImporterImplementation::BuiltIn,
        )
        .expect("register first importer");

    assert_eq!(
        registry.register(
            CatalogImporter::new("shared", &["second"]),
            ImporterImplementation::BuiltIn,
        ),
        Err(ImporterCatalogError::DuplicateImporterId {
            id: "shared".to_string()
        })
    );
    assert_eq!(registry.catalog().importers().len(), 1);
    assert_eq!(
        registry.resolve_extension("second").err(),
        Some(ImporterResolutionError::UnknownExtension {
            extension: "second".to_string()
        })
    );
}

#[test]
fn duplicate_normalized_extensions_in_one_importer_are_rejected() {
    let mut registry = ImporterRegistry::new("acacia-test-engine").unwrap();
    assert_eq!(
        registry.register(
            CatalogImporter::new("image", &["PNG", "png"]),
            ImporterImplementation::BuiltIn,
        ),
        Err(ImporterCatalogError::DuplicateDeclaredExtension {
            id: "image".to_string(),
            extension: "png".to_string(),
        })
    );
    assert!(registry.catalog().importers().is_empty());
}

#[test]
fn empty_and_malformed_metadata_are_rejected() {
    let cases = [
        (
            CatalogImporter::new("", &["txt"]),
            ImporterCatalogError::EmptyId,
        ),
        (
            CatalogImporter::new("bad id", &["txt"]),
            ImporterCatalogError::MalformedId {
                id: "bad id".to_string(),
            },
        ),
        (
            CatalogImporter::new("empty-algorithm", &["txt"]).with_algorithm_version(""),
            ImporterCatalogError::EmptyAlgorithmIdentity {
                id: "empty-algorithm".to_string(),
            },
        ),
        (
            CatalogImporter::new("empty-package", &["txt"]).with_package(""),
            ImporterCatalogError::EmptyPackage {
                id: "empty-package".to_string(),
            },
        ),
        (
            CatalogImporter::new("bad-package", &["txt"]).with_package("bad package"),
            ImporterCatalogError::MalformedPackage {
                id: "bad-package".to_string(),
                package: "bad package".to_string(),
            },
        ),
        (
            CatalogImporter::new("empty-extensions", &[]),
            ImporterCatalogError::EmptyExtensions {
                id: "empty-extensions".to_string(),
            },
        ),
        (
            CatalogImporter::new("leading-dot", &[".png"]),
            ImporterCatalogError::MalformedExtension {
                id: "leading-dot".to_string(),
                extension: ".png".to_string(),
            },
        ),
        (
            CatalogImporter::new("non-ascii", &["pñg"]),
            ImporterCatalogError::MalformedExtension {
                id: "non-ascii".to_string(),
                extension: "pñg".to_string(),
            },
        ),
    ];

    for (importer, expected) in cases {
        let mut registry = ImporterRegistry::new("acacia-test-engine").unwrap();
        assert_eq!(
            registry.register(importer, ImporterImplementation::BuiltIn),
            Err(expected)
        );
        assert!(registry.catalog().importers().is_empty());
    }
}

#[test]
fn explicit_unknown_importer_id_is_an_error() {
    let registry = ImporterRegistry::new("acacia-test-engine").unwrap();
    assert_eq!(
        registry.resolve_by_id("missing").err(),
        Some(ImporterResolutionError::UnknownImporterId {
            id: "missing".to_string()
        })
    );
}

#[test]
fn registry_construction_rejects_noncanonical_engine_identity() {
    assert!(matches!(
        ImporterRegistry::new(" engine "),
        Err(ImporterCatalogError::NonCanonicalEngineIdentity)
    ));
    assert!(matches!(
        ImporterRegistry::with_defaults("engine\nidentity"),
        Err(ImporterCatalogError::NonCanonicalEngineIdentity)
    ));
}

#[cfg(feature = "acacia-import-aseprite")]
#[test]
fn aseprite_extensions_have_one_independent_package_owner() {
    let render2d = ImporterRegistry::with_package_filter("acacia-test-engine", |package| {
        matches!(package, "acacia-core" | "acacia-render" | "acacia-render2d")
    })
    .unwrap();
    assert!(!render2d.has_importer_for_file(Path::new("hero.ase")));
    assert!(!render2d.has_importer_for_file(Path::new("hero.aseprite")));

    let aseprite = ImporterRegistry::with_package_filter("acacia-test-engine", |package| {
        matches!(
            package,
            "acacia-core" | "acacia-render" | "acacia-render2d" | "acacia-import-aseprite"
        )
    })
    .unwrap();
    for source in ["hero.ase", "hero.aseprite"] {
        let metadata = aseprite
            .resolve(Path::new(source))
            .expect("Aseprite package owns both native extensions")
            .metadata();
        assert_eq!(metadata.id, "aseprite");
        assert_eq!(metadata.package, "acacia-import-aseprite");
    }
}
