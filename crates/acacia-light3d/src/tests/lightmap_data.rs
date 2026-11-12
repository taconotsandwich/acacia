use super::*;

#[test]
fn directional_lightmap_round_trips_coefficients_coverage_and_node_path() {
    let sample = ProbeVolumeSample {
        l0: Vec3::new(2.0, 3.0, 4.0),
        l1: [Vec3::splat(0.5), Vec3::splat(-0.25), Vec3::splat(1.0)],
        validity: 1.0,
        sky_visibility: [0.0; 4],
    };
    let data = LightmapData::from_samples([2, 1], &[sample, ProbeVolumeSample::default()]).unwrap();
    assert_eq!(data.sample(0), Some(sample));
    assert_eq!(data.sample(1).unwrap().validity, 0.0);
    let decoded = LightmapData::decode(&data.encode().unwrap()).unwrap();
    assert_eq!(decoded, data);
    let mut context = LoadContext::new(acacia_core::AssetId::new());
    assert_eq!(
        LightmapDataLoader
            .load(&data.encode().unwrap(), &mut context)
            .unwrap(),
        data
    );
    assert_eq!(decoded.size(), [2, 1]);
    assert_eq!(data.sample(2), None);
    assert_eq!(
        LightmapData::baked_path(Path::new("room.acacia"), Uuid::from_u128(1)),
        Path::new("room.lighting-lightmap-00000000-0000-0000-0000-000000000001.acaciadata")
    );
    for normal in [Vec3::X, Vec3::Y, Vec3::NEG_Z] {
        let decoded = decoded.sample(0).unwrap();
        let value = |s: ProbeVolumeSample| {
            s.l0 + s.l1[0] * normal.x + s.l1[1] * normal.y + s.l1[2] * normal.z
        };
        assert_eq!(value(sample), value(decoded));
    }
}

#[test]
fn directional_lightmap_rejects_invalid_sizes_and_truncated_payloads() {
    for size in [[0, 1], [1, 2049], [u32::MAX, u32::MAX]] {
        assert!(LightmapData::new(size, Vec::new()).is_err());
    }
    let bytes = LightmapData::new([1, 1], vec![0; 16])
        .unwrap()
        .encode()
        .unwrap();
    assert!(LightmapData::decode(&bytes[..bytes.len() - 1]).is_err());
    let mut extra = bytes.clone();
    extra.push(0);
    assert!(LightmapData::decode(&extra).is_err());
    let mut version = bytes;
    version[4] = 2;
    assert!(LightmapData::decode(&version).is_err());
}

#[test]
fn coverage_premultiplies_coefficients_for_filtering_and_clears_empty_texels() {
    let source = ProbeVolumeSample {
        l0: Vec3::splat(4.0),
        l1: [Vec3::splat(2.0); 3],
        validity: 0.5,
        ..Default::default()
    };
    let empty = ProbeVolumeSample {
        validity: 0.0,
        ..source
    };
    let data = LightmapData::from_samples([2, 1], &[source, empty]).unwrap();
    let partial = data.sample(0).unwrap();
    assert_eq!(partial.l0, Vec3::splat(2.0));
    assert_eq!(partial.validity, 0.5);
    assert_eq!(data.sample(1).unwrap(), ProbeVolumeSample::default());
    let filtered_l0 = partial.l0 * 0.5;
    let filtered_coverage = partial.validity * 0.5;
    assert_eq!(filtered_l0 / filtered_coverage, source.l0);
    assert_eq!(partial.l1[0] / partial.validity, source.l1[0]);
}
