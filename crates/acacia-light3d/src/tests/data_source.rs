use crate::{LightmapData, ProbeVolumeData, ReflectionProbeData};
use acacia_core::Asset;

#[test]
fn typed_lighting_sources_preserve_half_bits_and_validate_dimensions() {
    let cube = ReflectionProbeData::new(1, 1, (0..24).collect()).unwrap();
    let probes = ProbeVolumeData::new([2; 3], (0..160).collect()).unwrap();
    let lightmap = LightmapData::new([1; 2], (0..16).collect()).unwrap();
    assert_eq!(
        ReflectionProbeData::from_source(&cube.to_source().unwrap()).unwrap(),
        cube
    );
    assert_eq!(
        ProbeVolumeData::from_source(&probes.to_source().unwrap()).unwrap(),
        probes
    );
    assert_eq!(
        LightmapData::from_source(&lightmap.to_source().unwrap()).unwrap(),
        lightmap
    );
    for (source, expected_type) in [
        (cube.to_source().unwrap(), ReflectionProbeData::TYPE_NAME),
        (probes.to_source().unwrap(), ProbeVolumeData::TYPE_NAME),
        (lightmap.to_source().unwrap(), LightmapData::TYPE_NAME),
    ] {
        assert_eq!(
            toml::from_str::<toml::Value>(&source).unwrap()["type"].as_str(),
            Some(expected_type)
        );
    }
    assert!(
        ReflectionProbeData::from_source(
            &cube
                .to_source()
                .unwrap()
                .replace("face_size = 1", "face_size = 3")
        )
        .is_err()
    );
    assert!(
        ProbeVolumeData::from_source(
            &probes
                .to_source()
                .unwrap()
                .replace("counts = [2, 2, 2]", "counts = [1, 2, 2]")
        )
        .is_err()
    );
    assert!(
        LightmapData::from_source(
            &lightmap
                .to_source()
                .unwrap()
                .replace("size = [1, 1]", "size = [0, 1]")
        )
        .is_err()
    );
    assert!(LightmapData::from_source(&(lightmap.to_source().unwrap() + "unknown = 1\n")).is_err());
    assert!(ReflectionProbeData::from_source(&probes.to_source().unwrap()).is_err());
}

#[test]
fn runtime_typed_payloads_reject_old_headers_wrong_types_and_invalid_fields() {
    assert!(ReflectionProbeData::decode(b"ACUB\x01\0\0\0").is_err());
    assert!(ProbeVolumeData::decode(b"APRV\x02\0\0\0").is_err());
    assert!(LightmapData::decode(b"ALMP\x01\0\0\0").is_err());
    let cube = ReflectionProbeData::new(1, 1, vec![0; 24]).unwrap();
    assert!(LightmapData::decode(&cube.encode()).is_err());
    let invalid = acacia_binary::typed_payload::encode(
        ReflectionProbeData::TYPE_NAME,
        &(0u32, 1u32, Vec::<u16>::new()),
    );
    assert!(ReflectionProbeData::decode(&invalid).is_err());
}
