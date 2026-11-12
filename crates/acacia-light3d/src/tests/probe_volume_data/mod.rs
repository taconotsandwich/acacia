use super::*;
use acacia_loader::AssetLoader;

fn ramp(probes: usize) -> Vec<ProbeVolumeSample> {
    (0..probes)
        .map(|index| {
            let i = index as f32;
            ProbeVolumeSample {
                l0: Vec3::new(i, 2.0 * i, 0.5),
                l1: [Vec3::splat(-0.25), Vec3::new(0.0, i, 1.0), Vec3::splat(4.0)],
                sky_visibility: [0.5, -0.25, 0.125, 0.0],
                validity: 1.0,
            }
        })
        .collect()
}

#[test]
fn probe_volume_data_is_keyed_by_scene_and_node() {
    let node = "d30d537a-dc23-42ba-a417-063c6158d05a".parse().unwrap();
    assert_eq!(
        ProbeVolumeData::baked_path(Path::new("scenes/room.acacia"), node),
        Path::new("scenes/room.lighting-probes-d30d537a-dc23-42ba-a417-063c6158d05a.acaciadata")
    );
}

#[test]
fn probe_volume_data_packs_coefficient_blocks_and_round_trips() {
    let samples = ramp(12);
    let data = ProbeVolumeData::from_samples([2, 3, 2], &samples).unwrap();
    assert_eq!(data.probe_count(), 12);
    assert_eq!(data.rgba16_float().len(), 12 * 20);
    let at = |block: usize, probe: usize, channel: usize| {
        f32::from(f16::from_bits(
            data.rgba16_float()[(block * 12 + probe) * 4 + channel],
        ))
    };
    assert_eq!(at(0, 5, 0), 5.0);
    assert_eq!(at(0, 5, 1), 10.0);
    assert_eq!(at(0, 5, 3), 1.0, "validity rides in l0's alpha");
    assert_eq!(at(1, 5, 0), -0.25);
    assert_eq!(at(2, 5, 1), 5.0);
    assert_eq!(at(3, 5, 3), 0.0);
    assert_eq!(at(4, 5, 0), 0.5);
    assert_eq!(at(4, 5, 1), -0.25);
    for (index, sample) in samples.iter().enumerate() {
        assert_eq!(data.sample(index), Some(*sample));
    }
    assert_eq!(data.sample(12), None);

    let bytes = data.encode().unwrap();
    assert_eq!(
        acacia_binary::typed_payload::decode::<ProbeVolumeData>(ProbeVolumeData::TYPE_NAME, &bytes)
            .unwrap(),
        data
    );
    assert_eq!(ProbeVolumeData::decode(&bytes).unwrap(), data);
    let mut context = acacia_loader::LoadContext::new(acacia_core::AssetId::new());
    assert_eq!(
        ProbeVolumeDataLoader.load(&bytes, &mut context).unwrap(),
        data
    );
}

#[test]
fn probe_volume_samples_clamp_to_the_half_float_range() {
    let mut samples = ramp(8);
    samples[0].l0 = Vec3::new(1e9, -1e9, f32::NAN);
    let data = ProbeVolumeData::from_samples([2, 2, 2], &samples).unwrap();
    let sample = data.sample(0).unwrap();
    assert_eq!(sample.l0, Vec3::new(65504.0, -65504.0, 0.0));
}

#[test]
fn probe_volume_data_rejects_invalid_counts_lengths_and_headers() {
    for counts in [[1, 2, 2], [2, 65, 2], [0, 0, 0]] {
        assert!(
            ProbeVolumeData::new(counts, Vec::new()).is_err(),
            "{counts:?}"
        );
        assert!(
            ProbeVolumeData::from_samples(counts, &[]).is_err(),
            "{counts:?}"
        );
    }
    assert!(ProbeVolumeData::new([2, 2, 2], vec![0; 127]).is_err());
    assert!(ProbeVolumeData::from_samples([2, 2, 2], &ramp(7)).is_err());
    let bytes = ProbeVolumeData::new([2, 2, 2], vec![0; 160])
        .unwrap()
        .encode()
        .unwrap();
    let mut trailing = bytes.clone();
    trailing.push(0);
    let mut version = bytes.clone();
    version[4] = 2;
    for invalid in [&bytes[..bytes.len() - 1], &trailing, &version, &bytes[..19]] {
        assert!(ProbeVolumeData::decode(invalid).is_err());
    }
    let mut context = acacia_loader::LoadContext::new(acacia_core::AssetId::new());
    assert!(ProbeVolumeDataLoader.load(&trailing, &mut context).is_err());
}
