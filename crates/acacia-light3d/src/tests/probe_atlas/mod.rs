use super::*;
use crate::ProbeVolumeSample;
use half::f16;

/// A volume of `counts` probes whose every value names its probe, block
/// and channel: `volume * 100 + probe * 4 + block`, channel ignored. The
/// values stay whole numbers under 2048, which f16 holds exactly.
fn volume(counts: [u32; 3], priority: i32, id: f32) -> (ProbeVolume, ProbeVolumeData) {
    let volume = ProbeVolume {
        size: Vec3::new(
            (counts[0] - 1) as f32,
            (counts[1] - 1) as f32,
            (counts[2] - 1) as f32,
        ),
        spacing: 1.0,
        priority,
        ..Default::default()
    };
    assert_eq!(volume.probe_counts(), counts);
    let probes = (counts[0] * counts[1] * counts[2]) as usize;
    let samples: Vec<ProbeVolumeSample> = (0..probes)
        .map(|probe| {
            let value = |block: f32| Vec3::splat(id * 100.0 + probe as f32 * 4.0 + block);
            ProbeVolumeSample {
                l0: value(0.0),
                l1: [value(1.0), value(2.0), value(3.0)],
                sky_visibility: [value(4.0).x; 4],
                validity: 1.0,
            }
        })
        .collect();
    let data = ProbeVolumeData::from_samples(counts, &samples).unwrap();
    (volume, data)
}

fn entry<'a>(
    position: Vec3,
    rotation: Quat,
    pair: &'a (ProbeVolume, ProbeVolumeData),
) -> ProbeVolumeAtlasEntry<'a> {
    ProbeVolumeAtlasEntry {
        position,
        rotation,
        volume: &pair.0,
        data: &pair.1,
    }
}

fn texel(atlas: &ProbeVolumeAtlas, [x, y, z]: [u32; 3]) -> f32 {
    let [width, height, _] = atlas.extent();
    let at = (((z * height + y) * width + x) * 4) as usize;
    f16::from_bits(atlas.rgba16_float()[at]).into()
}

#[test]
fn atlas_stacks_volumes_by_priority_in_coefficient_slabs() {
    let low = volume([2, 2, 2], 0, 1.0);
    let high = volume([3, 2, 3], 5, 2.0);
    let atlas = ProbeVolumeAtlas::pack(&[
        entry(Vec3::ZERO, Quat::IDENTITY, &low),
        entry(Vec3::ZERO, Quat::IDENTITY, &high),
    ])
    .unwrap();
    // Width and height fit the largest volume; each slab holds 3 + 2 layers.
    assert_eq!(atlas.extent(), [6, 2, 20]);
    let table = atlas.table();
    assert_eq!((table.count, table.slab_depth), (2, 5));
    assert_eq!(table.volumes[0].counts_offset, [3, 2, 3, 0]);
    assert_eq!(table.volumes[1].counts_offset, [2, 2, 2, 3]);
    assert_eq!(table.volumes[2], GpuProbeVolume::zeroed());
    // High: probe (2, 1, 2) is 2 + 3 * (1 + 2 * 2) = 17.
    assert_eq!(texel(&atlas, [2, 1, 2]), 268.0);
    assert_eq!(texel(&atlas, [2, 1, 3 * 5 + 2]), 271.0);
    assert_eq!(texel(&atlas, [5, 1, 2]), 272.0);
    // Low: probe (1, 1, 1) is 7, at z offset 3 in every slab.
    assert_eq!(texel(&atlas, [1, 1, 3 + 1]), 128.0);
    assert_eq!(texel(&atlas, [1, 1, 5 + 3 + 1]), 129.0);
    assert_eq!(texel(&atlas, [1, 1, 2 * 5 + 3 + 1]), 130.0);
    // Low's column past its own width stays empty.
    assert_eq!(texel(&atlas, [2, 0, 3]), 0.0);
}

#[test]
fn atlas_table_maps_world_points_into_each_volume_frame() {
    let pair = volume([2, 2, 2], 0, 1.0);
    let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let position = Vec3::new(10.0, 2.0, 0.0);
    let atlas = ProbeVolumeAtlas::pack(&[entry(position, rotation, &pair)]).unwrap();
    let row = &atlas.table().volumes[0];
    let world = position + rotation * Vec3::new(0.25, -0.5, 0.125);
    let local: Vec<f32> = row
        .world_to_local
        .iter()
        .map(|r| Vec3::new(r[0], r[1], r[2]).dot(world) + r[3])
        .collect();
    for (axis, expected) in [0.25, -0.5, 0.125].into_iter().enumerate() {
        assert!((local[axis] - expected).abs() < 1e-5, "{local:?}");
    }
    assert_eq!(row.half_size_blend, [0.5, 0.5, 0.5, 1.0]);
}

#[test]
fn atlas_rejects_too_many_invalid_or_mismatched_volumes() {
    let pair = volume([2, 2, 2], 0, 1.0);
    let entries = vec![entry(Vec3::ZERO, Quat::IDENTITY, &pair); MAX_PROBE_VOLUMES + 1];
    assert_eq!(
        ProbeVolumeAtlas::pack(&entries),
        Err(ProbeVolumeAtlasError::TooManyVolumes(MAX_PROBE_VOLUMES + 1))
    );
    assert!(ProbeVolumeAtlas::pack(&entries[..MAX_PROBE_VOLUMES]).is_ok());
    let resized = ProbeVolume {
        size: Vec3::splat(3.0),
        ..pair.0.clone()
    };
    assert_eq!(
        ProbeVolumeAtlas::pack(&[ProbeVolumeAtlasEntry {
            volume: &resized,
            ..entry(Vec3::ZERO, Quat::IDENTITY, &pair)
        }]),
        Err(ProbeVolumeAtlasError::CountsMismatch {
            entry: 0,
            volume: [4, 4, 4],
            data: [2, 2, 2],
        })
    );
    assert_eq!(
        ProbeVolumeAtlas::pack(&[entry(Vec3::NAN, Quat::IDENTITY, &pair)]),
        Err(ProbeVolumeAtlasError::InvalidVolume(0))
    );
}

#[test]
fn an_empty_atlas_still_binds_one_texel_per_block() {
    let atlas = ProbeVolumeAtlas::pack(&[]).unwrap();
    assert_eq!(atlas, ProbeVolumeAtlas::empty());
    assert_eq!(atlas.extent(), [2, 1, 4]);
    assert_eq!(atlas.table().count, 0);
    assert!(atlas.rgba16_float().iter().all(|&channel| channel == 0));
}

#[test]
fn maximum_probe_volumes_fit_portable_texture_dimensions() {
    let pair = volume([2, 2, 64], 0, 0.0);
    let entries = vec![entry(Vec3::ZERO, Quat::IDENTITY, &pair); MAX_PROBE_VOLUMES];
    let atlas = ProbeVolumeAtlas::pack(&entries).unwrap();
    assert_eq!(atlas.extent(), [4, 2, 2048]);
}
