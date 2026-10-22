use super::*;
use acacia_asset::{
    ImportStage, ImportTarget, ImporterCatalog, ImporterCatalogEntry, ImporterDeclaration,
    ImporterImplementation, ImporterMetadata, ImporterSettingsSchema,
};

use crate::{WorkerCatalogProvenanceError, WorkerInitialization, WorkerReady};

fn assembly(path: &str, byte: u8) -> ManagedImporterAssembly {
    ManagedImporterAssembly::new(path, Sha256Digest::from_bytes([byte; 32])).unwrap()
}

fn runtime(
    assemblies: Vec<ManagedImporterAssembly>,
) -> Result<ManagedImporterRuntime, ManagedImporterRuntimeError> {
    ManagedImporterRuntime::new("/dotnet/libhostfxr.so", "/editor/dotnet", assemblies)
}

fn initialization() -> WorkerInitialization {
    WorkerInitialization::new(
        "engine-build-42",
        ImportTarget::default(),
        Vec::new(),
        Vec::new(),
    )
    .unwrap()
}

fn managed_ready(assembly_sha256: Sha256Digest) -> WorkerReady {
    let entry = ImporterCatalogEntry::new(
        ImporterDeclaration::new(
            ImporterMetadata::new("acme.csv-table", "1", "acme", ["csv"], ImportStage::Source),
            ImporterSettingsSchema::empty(),
        )
        .unwrap(),
        ImporterImplementation::Managed { assembly_sha256 },
        "engine-build-42",
    )
    .unwrap();
    WorkerReady::new(
        ImporterCatalog::new(vec![entry]).unwrap(),
        "worker-build-42",
    )
    .unwrap()
}

#[test]
fn managed_importers_roundtrip_through_the_initialization_wire() {
    let initialization = initialization().with_managed_importers(
        runtime(vec![
            assembly("/project/a.dll", 1),
            assembly("/project/b.dll", 2),
        ])
        .unwrap(),
    );

    let encoded = serde_json::to_vec(&initialization).unwrap();

    assert_eq!(
        serde_json::from_slice::<WorkerInitialization>(&encoded).unwrap(),
        initialization
    );
}

#[test]
fn managed_importer_runtime_rejects_malformed_declarations() {
    assert!(matches!(
        ManagedImporterAssembly::new("project/a.dll", Sha256Digest::from_bytes([1; 32])),
        Err(ManagedImporterRuntimeError::MalformedPath { .. })
    ));
    assert!(matches!(
        ManagedImporterRuntime::new(
            "/dotnet/libhostfxr\n.so",
            "/editor/dotnet",
            vec![assembly("/project/a.dll", 1)],
        ),
        Err(ManagedImporterRuntimeError::MalformedPath { .. })
    ));
    assert_eq!(
        runtime(Vec::new()),
        Err(ManagedImporterRuntimeError::NoAssemblies)
    );
    assert!(matches!(
        runtime(vec![
            assembly("/project/b.dll", 1),
            assembly("/project/a.dll", 2),
        ]),
        Err(ManagedImporterRuntimeError::UnsortedAssemblies { .. })
    ));
    assert!(matches!(
        runtime(vec![
            assembly("/project/a.dll", 1),
            assembly("/project/b.dll", 1),
        ]),
        Err(ManagedImporterRuntimeError::DuplicateAssemblyDigest { .. })
    ));
    let encoded = br#"{
        "hostfxr_path":"/dotnet/libhostfxr.so",
        "editor_assembly_dir":"/editor/dotnet",
        "assemblies":[]
    }"#;
    assert!(serde_json::from_slice::<ManagedImporterRuntime>(encoded).is_err());
}

#[test]
fn ready_catalog_provenance_requires_a_declared_managed_assembly() {
    let declared = Sha256Digest::from_bytes([1; 32]);
    let declaring = initialization().with_managed_importers(
        runtime(vec![ManagedImporterAssembly::new(
            "/project/a.dll",
            declared.clone(),
        )
        .unwrap()])
        .unwrap(),
    );

    managed_ready(declared.clone())
        .validate_catalog_provenance(&declaring)
        .unwrap();
    assert!(matches!(
        managed_ready(Sha256Digest::from_bytes([2; 32])).validate_catalog_provenance(&declaring),
        Err(WorkerCatalogProvenanceError::UndeclaredManagedAssembly { .. })
    ));
    assert!(matches!(
        managed_ready(declared).validate_catalog_provenance(&initialization()),
        Err(WorkerCatalogProvenanceError::UndeclaredManagedAssembly { .. })
    ));
}
