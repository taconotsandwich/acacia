use super::*;
use crate::ProbeVolumeSample;
use acacia_core::Vector3;
use half::f16;

fn volume(counts: [u32; 3], priority: i32, id: f32) -> (ProbeVolume, ProbeVolumeData) {
    let volume = ProbeVolume {
        size: Vector3::new((counts[0] - 1) as f32, (counts[1] - 1) as f32, (counts[2] - 1) as f32),
        spacing: 1.0,
        priority,
        ..Default::default()
    };
    let probes = (counts[0] * counts[1] * counts[2]) as usize;
    let samples: Vec<_> = (0..probes)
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
    (volume, ProbeVolumeData::from_samples(counts, &samples).unwrap())
}

fn entry<'a>(position: Vec3, rotation: Quat, pair: &'a (ProbeVolume, ProbeVolumeData)) -> ProbeVolumeAtlasEntry<'a> {
    ProbeVolumeAtlasEntry {
        position,
        rotation,
        volume: &pair.0,
        data: &pair.1,
    }
}

fn red(atlas: &ProbeVolumeAtlas, slot: usize, block: u32, [x, y, z]: [u32; 3]) -> f32 {
    let row = &atlas.table().volumes[slot];
    let [nx, slice, probes, _] = row.strides_priority;
    let index = row.counts_offset[3] + block * probes + z * slice + y * nx + x;
    f16::from_bits(atlas.rgba16_float()[index as usize * 4]).into()
}

#[test]
fn atlas_packs_priority_order_and_asymmetric_coefficient_blocks_without_padding() {
    let low = volume([2, 2, 2], -3, 1.0);
    let high = volume([3, 2, 3], 5, 2.0);
    let atlas = ProbeVolumeAtlas::pack(&[
        entry(Vec3::ZERO, Quat::IDENTITY, &low),
        entry(Vec3::ZERO, Quat::IDENTITY, &high),
    ])
    .unwrap();
    let table = atlas.table();
    assert_eq!((table.count, table.payload_texels), (2, 130));
    assert_eq!(table.volumes[0].counts_offset, [3, 2, 3, 0]);
    assert_eq!(table.volumes[0].strides_priority, [3, 6, 18, 5]);
    assert_eq!(table.volumes[1].counts_offset, [2, 2, 2, 90]);
    assert_eq!(table.volumes[1].strides_priority, [2, 4, 8, (-3i32) as u32]);
    assert_eq!(table.volumes[2], GpuProbeVolume::zeroed());
    assert_eq!(red(&atlas, 0, 0, [2, 1, 2]), 268.0);
    assert_eq!(red(&atlas, 0, 3, [2, 1, 2]), 271.0);
    assert_eq!(red(&atlas, 0, 4, [2, 1, 2]), 272.0);
    assert_eq!(red(&atlas, 1, 0, [1, 1, 1]), 128.0);
    assert_eq!(red(&atlas, 1, 1, [1, 1, 1]), 129.0);
    assert_eq!(red(&atlas, 1, 2, [1, 1, 1]), 130.0);
    let high_len = high.1.rgba16_float().len();
    assert_eq!(&atlas.rgba16_float()[..high_len], high.1.rgba16_float());
    assert_eq!(&atlas.rgba16_float()[high_len..], low.1.rgba16_float());
    assert_eq!(atlas.buffer_size(), 1824);
}

#[test]
fn atlas_table_maps_world_points_into_each_volume_frame() {
    let pair = volume([2, 2, 2], 0, 1.0);
    let rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let position = Vec3::new(10.0, 2.0, 0.0);
    let atlas = ProbeVolumeAtlas::pack(&[entry(position, rotation, &pair)]).unwrap();
    let row = &atlas.table().volumes[0];
    let world = position + rotation * Vec3::new(0.25, -0.5, 0.125);
    for (axis, expected) in [0.25, -0.5, 0.125].into_iter().enumerate() {
        let r = row.world_to_local[axis];
        let local = Vec3::new(r[0], r[1], r[2]).dot(world) + r[3];
        assert!((local - expected).abs() < 1e-5, "{local}");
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
        size: Vector3::splat(3.0),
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
            data: [2, 2, 2]
        })
    );
    assert_eq!(
        ProbeVolumeAtlas::pack(&[entry(Vec3::NAN, Quat::IDENTITY, &pair)]),
        Err(ProbeVolumeAtlasError::InvalidVolume(0))
    );
    assert_eq!(
        ProbeVolumeAtlas::pack(&[entry(Vec3::ZERO, Quat::from_xyzw(0.0, 0.0, 0.0, 0.0), &pair)]),
        Err(ProbeVolumeAtlasError::InvalidVolume(0))
    );
}

#[test]
fn atlas_rejects_nonfinite_half_data_and_preserves_finite_asset_bits() {
    let (volume, data) = volume([2, 2, 2], 0, 1.0);
    let mut channels = data.rgba16_float().to_vec();
    channels[..3].copy_from_slice(&[0x8000, 0x0001, 0x7bff]);
    let finite = ProbeVolumeData::new(data.counts(), channels.clone()).unwrap();
    let pair = (volume.clone(), finite.clone());
    let atlas = ProbeVolumeAtlas::pack(&[entry(Vec3::ZERO, Quat::IDENTITY, &pair)]).unwrap();
    assert_eq!(atlas.rgba16_float(), finite.rgba16_float());
    assert_eq!(ProbeVolumeData::decode(&finite.encode().unwrap()).unwrap(), finite);
    for bits in [0x7c00, 0xfc00, 0x7e00] {
        channels[0] = bits;
        let bad = (
            volume.clone(),
            ProbeVolumeData::new(data.counts(), channels.clone()).unwrap(),
        );
        assert_eq!(
            ProbeVolumeAtlas::pack(&[entry(Vec3::ZERO, Quat::IDENTITY, &bad)]),
            Err(ProbeVolumeAtlasError::NonfiniteData(0))
        );
    }
}

#[test]
fn an_empty_atlas_binds_a_zero_count_and_minimum_runtime_array() {
    let atlas = ProbeVolumeAtlas::pack(&[]).unwrap();
    assert_eq!(atlas, ProbeVolumeAtlas::empty());
    assert_eq!(std::mem::size_of::<GpuProbeVolume>(), 96);
    assert_eq!(std::mem::size_of::<GpuProbeVolumeTable>(), 784);
    assert_eq!(atlas.buffer_size(), 800);
    assert!(atlas.rgba16_float().is_empty());
    assert!(atlas.gpu_bytes().iter().all(|&byte| byte == 0));
    assert!(gpu::checked_size(&atlas, 800, 800).is_ok());
    assert!(gpu::checked_size(&atlas, 799, 800).is_err());
}

#[test]
fn maximum_logical_atlas_including_metadata_fits_and_checks_actual_byte_limits() {
    let counts = [64; 3];
    let pair = (
        ProbeVolume {
            size: Vector3::splat(63.0),
            ..Default::default()
        },
        ProbeVolumeData::new(counts, vec![0; 64usize.pow(3) * PROBE_VOLUME_TEXELS_PER_PROBE * 4]).unwrap(),
    );
    let entries = vec![entry(Vec3::ZERO, Quat::IDENTITY, &pair); MAX_PROBE_VOLUMES];
    let atlas = ProbeVolumeAtlas::pack(&entries).unwrap();
    assert_eq!(atlas.table().payload_texels, 10_485_760);
    assert_eq!(atlas.buffer_size(), 83_886_864);
    assert!(gpu::checked_size(&atlas, 128 << 20, 256 << 20).is_ok());
    assert!(gpu::checked_size(&atlas, atlas.buffer_size() - 1, 256 << 20).is_err());
    assert!(gpu::checked_size(&atlas, 128 << 20, atlas.buffer_size() - 1).is_err());
}

#[test]
fn odd_probe_counts_pad_only_the_end_of_the_gpu_buffer() {
    let pair = volume([3; 3], 0, 1.0);
    let atlas = ProbeVolumeAtlas::pack(&[entry(Vec3::ZERO, Quat::IDENTITY, &pair)]).unwrap();
    assert_eq!(atlas.table().payload_texels, 135);
    assert_eq!(atlas.rgba16_float(), pair.1.rgba16_float());
    assert_eq!(atlas.buffer_size(), 1872);
    let bytes = atlas.gpu_bytes();
    assert_eq!(
        &bytes[784..1864],
        bytemuck::cast_slice::<u16, u8>(pair.1.rgba16_float())
    );
    assert_eq!(&bytes[1864..], &[0; 8]);
}

#[test]
fn lightmap_metadata_follows_volume_payload_without_changing_its_bits() {
    let row = crate::GpuLightmap {
        rect: [3, 5, 7, 11],
        layers: [12, 0, 0, 0],
    };
    let atlas = ProbeVolumeAtlas::empty().with_lightmaps(&[row]).unwrap();
    assert_eq!(std::mem::size_of::<crate::GpuLightmap>(), 32);
    assert_eq!(atlas.table()._pad, [1, 0]);
    assert_eq!(atlas.table().count, 0);
    assert_eq!(atlas.table().payload_texels, 0);
    let bytes = atlas.gpu_bytes();
    let start = std::mem::size_of::<GpuProbeVolumeTable>();
    assert_eq!(&bytes[start..start + 32], bytemuck::bytes_of(&row));
    assert_eq!(bytes.len() % 16, 0);
}

#[test]
fn lightmap_records_start_at_the_texel_after_the_volume_payload() {
    let pair = volume([3; 3], 0, 1.0);
    let row = crate::GpuLightmap {
        rect: [1, 2, 3, 4],
        layers: [4, 0, 0, 0],
    };
    let atlas = ProbeVolumeAtlas::pack(&[entry(Vec3::ZERO, Quat::IDENTITY, &pair)])
        .unwrap()
        .with_lightmaps(&[row, row])
        .unwrap();
    assert_eq!(atlas.table().payload_texels, 135);
    assert_eq!(atlas.table()._pad, [2, 135]);
}
