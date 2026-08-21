use super::*;

fn package(payload: Arc<[u8]>) -> ShaderArtifactPackage {
    let interface_digest = [3; 32];
    ShaderArtifactPackage::new(
        vec![ShaderDescriptor {
            label: Some("fixture".to_string()),
            package_digest: [1; 32],
            artifact_digest: [2; 32],
            interface_digest,
            artifact: ShaderArtifact {
                backend: BackendId::WGPU,
                format: ArtifactFormatId::WGPU_WGSL,
                payload,
                backend_abi: Arc::from([4, 5]),
            },
        }],
        vec![ShaderEntryPoint {
            stage: ShaderStage::Vertex,
            name: "vs_main".to_string(),
            id: ShaderEntryPointId::new(7, 1).unwrap(),
        }],
        Vec::new(),
    )
    .unwrap()
}

#[test]
fn round_trip_is_deterministic_and_shares_blobs() {
    let shared: Arc<[u8]> = Arc::from(*b"shader");
    let library = ShaderLibrary::from_packages([
        (
            VariantKey::new("b", BTreeSet::new()),
            package(Arc::clone(&shared)),
        ),
        (VariantKey::new("a", BTreeSet::new()), package(shared)),
    ])
    .unwrap();

    let encoded = library.encode().unwrap();
    assert_eq!(encoded, library.encode().unwrap());
    let decoded = ShaderLibrary::decode(&encoded).unwrap();
    assert_eq!(decoded.len(), 2);
    let a = decoded
        .package(&VariantKey::new("a", BTreeSet::new()))
        .unwrap();
    let b = decoded
        .package(&VariantKey::new("b", BTreeSet::new()))
        .unwrap();
    assert!(Arc::ptr_eq(
        &a.artifacts()[0].artifact.payload,
        &b.artifacts()[0].artifact.payload
    ));
}

#[test]
fn compresses_a_repetitive_library_and_round_trips_it() {
    let library = ShaderLibrary::from_packages((0..64).map(|index| {
        let payload: Arc<[u8]> = Arc::from(vec![index as u8; 512]);
        (
            VariantKey::new(format!("variant_{index}"), BTreeSet::new()),
            package(payload),
        )
    }))
    .unwrap();

    let encoded = library.encode().unwrap();
    let body_length = u64::from_le_bytes(encoded[9..17].try_into().unwrap());
    assert_eq!(encoded[8], LZ4, "a repetitive body must take the lz4 path");
    assert!(
        (encoded.len() as u64) < body_length,
        "container of {} bytes did not beat the {body_length} byte body",
        encoded.len()
    );
    assert_eq!(encoded, library.encode().unwrap());

    let decoded = ShaderLibrary::decode(&encoded).unwrap();
    assert_eq!(decoded.len(), 64);
    assert_eq!(
        decoded
            .package(&VariantKey::new("variant_7", BTreeSet::new()))
            .unwrap()
            .artifacts()[0]
            .artifact
            .payload
            .as_ref(),
        vec![7_u8; 512].as_slice()
    );
}

#[test]
fn rejects_an_unknown_compression_tag() {
    let library = ShaderLibrary::from_packages([(
        VariantKey::new("one", BTreeSet::new()),
        package(Arc::from(*b"shader")),
    )])
    .unwrap();
    let mut encoded = library.encode().unwrap();
    encoded[8] = 9;
    let Err(error) = ShaderLibrary::decode(&encoded) else {
        panic!("the decoder accepted a container it must reject");
    };
    assert_eq!(
        error.to_string(),
        "invalid baked shader library: unknown compression tag 9"
    );
}

#[test]
fn rejects_a_body_length_that_disagrees_with_the_payload() {
    let library = ShaderLibrary::from_packages([(
        VariantKey::new("one", BTreeSet::new()),
        package(Arc::from(*b"shader")),
    )])
    .unwrap();
    let mut encoded = library.encode().unwrap();
    let body_length = u64::from_le_bytes(encoded[9..17].try_into().unwrap());
    encoded[9..17].copy_from_slice(&(body_length + 1).to_le_bytes());
    let Err(error) = ShaderLibrary::decode(&encoded) else {
        panic!("the decoder accepted a container it must reject");
    };
    assert!(
        error.to_string().contains("disagrees"),
        "unexpected error: {error}"
    );

    encoded[9..17].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(ShaderLibrary::decode(&encoded).is_err());
}

#[test]
fn rejects_a_minor_version_it_does_not_know() {
    let library = ShaderLibrary::from_packages([(
        VariantKey::new("one", BTreeSet::new()),
        package(Arc::from(*b"shader")),
    )])
    .unwrap();
    let mut encoded = library.encode().unwrap();
    encoded[6..8].copy_from_slice(&(MINOR - 1).to_le_bytes());
    let Err(error) = ShaderLibrary::decode(&encoded) else {
        panic!("the decoder accepted a container it must reject");
    };
    assert_eq!(
        error.to_string(),
        format!(
            "invalid baked shader library: unsupported format version {MAJOR}.{}",
            MINOR - 1
        )
    );

    encoded[6..8].copy_from_slice(&(MINOR + 1).to_le_bytes());
    assert!(ShaderLibrary::decode(&encoded).is_err());
}

#[test]
fn rejects_truncation_and_trailing_bytes() {
    let library = ShaderLibrary::from_packages([(
        VariantKey::new("one", BTreeSet::new()),
        package(Arc::from(*b"shader")),
    )])
    .unwrap();
    let encoded = library.encode().unwrap();
    for length in 0..encoded.len() {
        assert!(ShaderLibrary::decode(&encoded[..length]).is_err());
    }
    let mut trailing = encoded;
    trailing.push(0);
    assert!(ShaderLibrary::decode(&trailing).is_err());
}

#[test]
fn encodes_an_empty_library_to_the_fallback_constant() {
    assert_eq!(
        ShaderLibrary::new().encode().unwrap().as_slice(),
        EMPTY_SHADER_LIBRARY.as_slice(),
        "crates/acacia-runtime/build.rs writes these bytes by hand"
    );
    let decoded = ShaderLibrary::decode(EMPTY_SHADER_LIBRARY).unwrap();
    assert!(decoded.is_empty());
}
