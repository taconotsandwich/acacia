use std::path::Path;

#[cfg(feature = "acacia-import-aseprite")]
use acacia_asset::PlatformProfile;
use acacia_asset::{
    AssetRegistryError, ImportContext, ImportResult, ImportStage, Importer, ImporterMetadata,
};

use super::{ImporterRegistrationError, ImporterRegistry, ImporterResolutionError};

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
        ImporterMetadata {
            id: self.id,
            algorithm_version: self.algorithm_version,
            package: self.package,
            extensions: self.extensions,
            stage: ImportStage::Source,
        }
    }

    fn import(&self, _ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        panic!("catalog tests never execute importers")
    }
}

#[test]
fn registration_normalizes_extensions_at_the_catalog_boundary() {
    let mut registry = ImporterRegistry::new();
    registry
        .register(CatalogImporter::new("image", &["PNG", "JpG"]))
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
        registry.descriptors()[0].extensions,
        vec!["png".to_string(), "jpg".to_string()]
    );
    assert_eq!(registry.descriptors()[0].algorithm_version, "catalog-test");
    assert_eq!(registry.descriptors()[0].package, "acacia-core");
    assert_eq!(registry.descriptors()[0].stage, ImportStage::Source);
}

#[test]
fn duplicate_extension_ownership_is_rejected_atomically() {
    let mut registry = ImporterRegistry::new();
    registry
        .register(CatalogImporter::new("first", &["PNG"]))
        .expect("register first importer");

    assert_eq!(
        registry.register(CatalogImporter::new("second", &["png"])),
        Err(ImporterRegistrationError::DuplicateExtensionOwner {
            extension: "png".to_string(),
            owner_id: "first".to_string(),
            contender_id: "second".to_string(),
        })
    );
    assert_eq!(registry.descriptors().len(), 1);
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
    let mut registry = ImporterRegistry::new();
    registry
        .register(CatalogImporter::new("shared", &["first"]))
        .expect("register first importer");

    assert_eq!(
        registry.register(CatalogImporter::new("shared", &["second"])),
        Err(ImporterRegistrationError::DuplicateImporterId {
            id: "shared".to_string()
        })
    );
    assert_eq!(registry.descriptors().len(), 1);
    assert_eq!(
        registry.resolve_extension("second").err(),
        Some(ImporterResolutionError::UnknownExtension {
            extension: "second".to_string()
        })
    );
}

#[test]
fn duplicate_normalized_extensions_in_one_importer_are_rejected() {
    let mut registry = ImporterRegistry::new();
    assert_eq!(
        registry.register(CatalogImporter::new("image", &["PNG", "png"])),
        Err(ImporterRegistrationError::DuplicateDeclaredExtension {
            id: "image".to_string(),
            extension: "png".to_string(),
        })
    );
    assert!(registry.descriptors().is_empty());
}

#[test]
fn empty_and_malformed_metadata_are_rejected() {
    let cases = [
        (
            CatalogImporter::new("", &["txt"]),
            ImporterRegistrationError::EmptyId,
        ),
        (
            CatalogImporter::new("bad id", &["txt"]),
            ImporterRegistrationError::MalformedId {
                id: "bad id".to_string(),
            },
        ),
        (
            CatalogImporter::new("empty-algorithm", &["txt"]).with_algorithm_version(""),
            ImporterRegistrationError::EmptyAlgorithmVersion {
                id: "empty-algorithm".to_string(),
            },
        ),
        (
            CatalogImporter::new("empty-package", &["txt"]).with_package(""),
            ImporterRegistrationError::EmptyPackage {
                id: "empty-package".to_string(),
            },
        ),
        (
            CatalogImporter::new("bad-package", &["txt"]).with_package("bad package"),
            ImporterRegistrationError::MalformedPackage {
                id: "bad-package".to_string(),
                package: "bad package".to_string(),
            },
        ),
        (
            CatalogImporter::new("empty-extensions", &[]),
            ImporterRegistrationError::EmptyExtensions {
                id: "empty-extensions".to_string(),
            },
        ),
        (
            CatalogImporter::new("leading-dot", &[".png"]),
            ImporterRegistrationError::MalformedExtension {
                id: "leading-dot".to_string(),
                extension: ".png".to_string(),
            },
        ),
        (
            CatalogImporter::new("non-ascii", &["pñg"]),
            ImporterRegistrationError::MalformedExtension {
                id: "non-ascii".to_string(),
                extension: "pñg".to_string(),
            },
        ),
    ];

    for (importer, expected) in cases {
        let mut registry = ImporterRegistry::new();
        assert_eq!(registry.register(importer), Err(expected));
        assert!(registry.descriptors().is_empty());
    }
}

#[test]
fn explicit_unknown_importer_id_is_an_error() {
    let registry = ImporterRegistry::new();
    assert_eq!(
        registry.resolve_by_id("missing").err(),
        Some(ImporterResolutionError::UnknownImporterId {
            id: "missing".to_string()
        })
    );
}

#[cfg(feature = "acacia-import-aseprite")]
#[test]
fn aseprite_extensions_have_one_independent_package_owner() {
    let render2d =
        ImporterRegistry::with_profile_and_filter(PlatformProfile::default(), |package| {
            matches!(package, "acacia-core" | "acacia-render" | "acacia-render2d")
        });
    assert!(!render2d.has_importer_for_file(Path::new("hero.ase")));
    assert!(!render2d.has_importer_for_file(Path::new("hero.aseprite")));

    let aseprite =
        ImporterRegistry::with_profile_and_filter(PlatformProfile::default(), |package| {
            matches!(
                package,
                "acacia-core" | "acacia-render" | "acacia-render2d" | "acacia-import-aseprite"
            )
        });
    for source in ["hero.ase", "hero.aseprite"] {
        let metadata = aseprite
            .resolve(Path::new(source))
            .expect("Aseprite package owns both native extensions")
            .metadata();
        assert_eq!(metadata.id, "aseprite");
        assert_eq!(metadata.package, "acacia-import-aseprite");
    }
}
