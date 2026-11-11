use super::*;

fn fixture() -> WgpuBackendAbi {
    WgpuBackendAbi {
        shader: ShaderAbiCore {
            interface_digest: [7; 32],
            entry_points: vec![
                ShaderAbiEntry {
                    id: ShaderEntryPointId::new(1, 2).unwrap(),
                    stage: ShaderStage::Vertex,
                    emitted_symbol: "vertex_main".to_string(),
                    extension: (),
                },
                ShaderAbiEntry {
                    id: ShaderEntryPointId::new(1, 3).unwrap(),
                    stage: ShaderStage::Compute,
                    emitted_symbol: "compute_main".to_string(),
                    extension: (),
                },
            ],
        },
        overrides: vec![
            WgpuOverrideMap {
                logical_id: 0,
                emitted_name: "first_override".to_string(),
            },
            WgpuOverrideMap {
                logical_id: 9,
                emitted_name: "second_override".to_string(),
            },
        ],
        immediate_data_size: 16,
        immediate_stages: ShaderStages::VERTEX | ShaderStages::COMPUTE,
    }
}

#[test]
fn codec_round_trips_canonical_abi() {
    let expected = fixture();
    let encoded = encode_wgpu_backend_abi(&expected).unwrap();
    assert_eq!(&encoded[4..8], &VERSION.to_le_bytes());
    assert_eq!(&encoded[8..10], &WGPU_API_MAJOR.to_le_bytes());
    assert_eq!(decode_wgpu_backend_abi(&encoded).unwrap(), expected);
}

#[test]
fn decoder_rejects_unsupported_version() {
    let mut encoded = encode_wgpu_backend_abi(&fixture()).unwrap();
    encoded[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        decode_wgpu_backend_abi(&encoded).unwrap_err().to_string(),
        format!(
            "wgpu shader ABI: unsupported version {}; expected 1",
            u32::MAX
        )
    );
}

#[test]
fn wgpu_api_major_matches_the_workspace_wgpu_pin() {
    let manifest = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml"));
    let pin = manifest
        .lines()
        .find_map(|line| line.strip_prefix("wgpu = { version = \"="))
        .expect("the workspace manifest pins wgpu to an exact version");
    let major = pin.split('.').next().unwrap();
    assert_eq!(major.parse::<u16>().unwrap(), WGPU_API_MAJOR);
}

#[test]
fn decoder_rejects_wrong_api_reserved_and_trailing_bytes() {
    let encoded = encode_wgpu_backend_abi(&fixture()).unwrap();
    let mut wrong_api = encoded.clone();
    wrong_api[8..10].copy_from_slice(&u16::MAX.to_le_bytes());
    assert!(decode_wgpu_backend_abi(&wrong_api).is_err());
    let mut reserved = encoded.clone();
    reserved[10] = 1;
    assert!(decode_wgpu_backend_abi(&reserved).is_err());
    let mut trailing = encoded;
    trailing.push(0);
    assert!(decode_wgpu_backend_abi(&trailing).is_err());
}

#[test]
fn encoder_rejects_noncanonical_and_inconsistent_abi() {
    let mut abi = fixture();
    abi.shader.entry_points.reverse();
    assert!(encode_wgpu_backend_abi(&abi).is_err());
    let mut abi = fixture();
    abi.immediate_stages = ShaderStages::FRAGMENT;
    assert!(encode_wgpu_backend_abi(&abi).is_err());
    let mut abi = fixture();
    abi.shader.entry_points.clear();
    assert!(encode_wgpu_backend_abi(&abi).is_err());
}

#[test]
fn encoder_rejects_invalid_and_reserved_wgsl_names() {
    for name in [
        "",
        "has space",
        "fn",
        "_",
        "__reserved",
        "9starts_with_digit",
    ] {
        let mut abi = fixture();
        abi.shader.entry_points[0].emitted_symbol = name.to_string();
        assert!(encode_wgpu_backend_abi(&abi).is_err(), "accepted {name:?}");
    }
}
