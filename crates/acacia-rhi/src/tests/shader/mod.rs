use std::{collections::BTreeSet, sync::Arc};

use crate::{
    ArtifactFormatId, BackendId, ShaderAbi, ShaderAbiCore, ShaderAbiEntry,
    ShaderAbiValidationError, ShaderArtifact, ShaderEntryPointId, ShaderStage,
};

#[test]
fn artifact_identity_is_open_and_backend_owned() {
    let custom = ArtifactFormatId::new(7).unwrap();
    let artifact = ShaderArtifact {
        backend: BackendId::WGPU,
        format: custom,
        payload: Arc::from([1]),
        backend_abi: Arc::from([2]),
    };
    assert_eq!(artifact.format.get(), 7);
}

#[test]
fn declared_artifact_formats_are_distinct_and_nonzero() {
    let formats = [
        ArtifactFormatId::WGPU_WGSL,
        ArtifactFormatId::METAL_LIBRARY,
        ArtifactFormatId::SPIR_V,
    ];
    for format in formats {
        assert!(ArtifactFormatId::new(format.get()).is_some());
    }
    let distinct = formats
        .iter()
        .map(|format| format.get())
        .collect::<BTreeSet<_>>();
    assert_eq!(distinct.len(), formats.len());
}

#[test]
fn entry_point_ids_require_both_identity_parts() {
    assert!(ShaderEntryPointId::new(1, 2).is_some());
    assert!(ShaderEntryPointId::new(0, 2).is_none());
    assert!(ShaderEntryPointId::new(1, 0).is_none());
}

#[test]
fn shader_abi_validate_common_rejects_the_shared_failures() {
    let id = |local| ShaderEntryPointId::new(1, local).unwrap();
    let entry = |local, emitted_symbol: &str| ShaderAbiEntry {
        id: id(local),
        stage: ShaderStage::Compute,
        emitted_symbol: emitted_symbol.to_owned(),
        extension: (),
    };
    let valid = ShaderAbi {
        interface_digest: [1; 32],
        entry_points: vec![entry(1, "first"), entry(2, "second")],
    };

    assert_eq!(valid.validate_common(), Ok(()));

    let zero_digest = ShaderAbi {
        interface_digest: [0; 32],
        entry_points: valid.entry_points.clone(),
    };
    assert_eq!(
        zero_digest.validate_common(),
        Err(ShaderAbiValidationError::ZeroInterfaceDigest)
    );

    let no_entries: ShaderAbiCore = ShaderAbi {
        interface_digest: [1; 32],
        entry_points: Vec::new(),
    };
    assert_eq!(
        no_entries.validate_common(),
        Err(ShaderAbiValidationError::NoEntryPoints)
    );

    let non_increasing = ShaderAbi {
        interface_digest: [1; 32],
        entry_points: vec![entry(1, "first"), entry(1, "second")],
    };
    assert_eq!(
        non_increasing.validate_common(),
        Err(
            ShaderAbiValidationError::EntryPointIdsNotStrictlyIncreasing {
                previous: id(1),
                current: id(1),
            }
        )
    );

    let empty_symbol = ShaderAbi {
        interface_digest: [1; 32],
        entry_points: vec![entry(1, "")],
    };
    assert_eq!(
        empty_symbol.validate_common(),
        Err(ShaderAbiValidationError::EmptyEmittedSymbol { id: id(1) })
    );

    let nul_symbol = ShaderAbi {
        interface_digest: [1; 32],
        entry_points: vec![entry(1, "contains\0nul")],
    };
    assert_eq!(
        nul_symbol.validate_common(),
        Err(ShaderAbiValidationError::EmittedSymbolContainsNul { id: id(1) })
    );

    let duplicate_symbol = ShaderAbi {
        interface_digest: [1; 32],
        entry_points: vec![entry(1, "duplicate"), entry(2, "duplicate")],
    };
    assert_eq!(
        duplicate_symbol.validate_common(),
        Err(ShaderAbiValidationError::DuplicateEmittedSymbol {
            symbol: "duplicate".to_owned(),
        })
    );
}
