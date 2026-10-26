//! The probe-volume atlas reaches the GPU texel for texel, and its table
//! byte for byte.

use acacia_gpu::api::{Buffer, BufferDescriptor, CommandEncoderDescriptor};
use acacia_gpu::{BufferUsages, GpuDevice, Origin3d};
use acacia_light3d::{
    ProbeVolume, ProbeVolumeAtlas, ProbeVolumeAtlasEntry, ProbeVolumeAtlasGpu, ProbeVolumeData,
    ProbeVolumeSample,
};
use glam::{Quat, Vec3};

fn baked(counts: [u32; 3], priority: i32, id: f32) -> (ProbeVolume, ProbeVolumeData) {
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
    let samples: Vec<_> = (0..counts.into_iter().product::<u32>())
        .map(|probe| {
            let value = |block: f32| Vec3::splat(id * 100.0 + probe as f32 + block * 0.25);
            ProbeVolumeSample {
                l0: value(0.0),
                l1: [value(1.0), value(2.0), value(3.0)],
                sky_visibility: [0.5, 0.25, -0.25, 0.0],
                validity: 0.5,
            }
        })
        .collect();
    (
        volume,
        ProbeVolumeData::from_samples(counts, &samples).unwrap(),
    )
}

fn pack(volumes: &[(ProbeVolume, ProbeVolumeData)]) -> ProbeVolumeAtlas {
    let entries: Vec<_> = volumes
        .iter()
        .enumerate()
        .map(|(index, (volume, data))| ProbeVolumeAtlasEntry {
            position: Vec3::new(index as f32 * 20.0, 1.0, -3.0),
            rotation: Quat::from_rotation_y(index as f32),
            volume,
            data,
        })
        .collect();
    ProbeVolumeAtlas::pack(&entries).unwrap()
}

fn read(gpu: &GpuDevice, buffer: &Buffer, after: acacia_gpu::SubmissionId) -> Vec<u8> {
    pollster::block_on(gpu.read_buffer(buffer, 0..buffer.size(), Some(after))).unwrap()
}

/// The atlas texture's Rgba16Float channels, read back row by row.
fn texels(gpu: &GpuDevice, atlas: &ProbeVolumeAtlasGpu) -> Vec<u16> {
    super::super::readback::texture_bytes(
        gpu,
        atlas.texture(),
        0,
        Origin3d::default(),
        atlas.texture().size(),
        8,
    )
    .as_chunks::<2>()
    .0
    .iter()
    .map(|word| u16::from_le_bytes(*word))
    .collect()
}

fn expected(atlas: &ProbeVolumeAtlas) -> Vec<u8> {
    let mut bytes = bytemuck::bytes_of(atlas.table()).to_vec();
    bytes.extend_from_slice(bytemuck::cast_slice(atlas.rgba16_float()));
    bytes.resize(atlas.buffer_size() as usize, 0);
    bytes
}

#[test]
fn probe_atlas_uploads_every_volume_texel_and_the_table() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let volumes = [baked([3, 2, 4], 0, 1.0), baked([2, 5, 2], 3, 2.0)];
    let atlas = pack(&volumes);
    let uploaded = ProbeVolumeAtlasGpu::new(&gpu, &atlas).unwrap();
    let got = bytes(&gpu, uploaded.buffer());
    assert_eq!(got, expected(&atlas));
    assert_eq!(&got[..784], bytemuck::bytes_of(atlas.table()));
    assert_eq!(
        &got[784..784 + atlas.rgba16_float().len() * 2],
        bytemuck::cast_slice::<u16, u8>(atlas.rgba16_float())
    );
}

#[test]
fn probe_atlas_upload_follows_the_volumes_as_they_change() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let empty = ProbeVolumeAtlas::empty();
    let mut uploaded = ProbeVolumeAtlasGpu::new(&gpu, &empty).unwrap();
    assert_eq!(uploaded.buffer().size(), 800);
    assert_eq!(bytes(&gpu, uploaded.buffer()), expected(&empty));
    let previous = uploaded.buffer().clone();
    let grown = pack(&[baked([4, 3, 2], 0, 1.0)]);
    uploaded = uploaded.upload(&gpu, &grown).unwrap();
    assert_eq!(bytes(&gpu, uploaded.buffer()), expected(&grown));
    assert_eq!(
        bytes(&gpu, &previous),
        expected(&empty),
        "an old live handle retains its previous allocation"
    );
    let same_size = uploaded.buffer().clone();
    let rebaked = pack(&[baked([4, 3, 2], 0, 7.0)]);
    uploaded = uploaded.upload(&gpu, &rebaked).unwrap();
    assert_eq!(bytes(&gpu, uploaded.buffer()), expected(&rebaked));
    assert_eq!(
        bytes(&gpu, &same_size),
        expected(&rebaked),
        "same-size upload rewrites the actual retained buffer"
    );
    uploaded = uploaded.upload(&gpu, &empty).unwrap();
    assert_eq!(uploaded.buffer().size(), 800);
    assert_eq!(bytes(&gpu, uploaded.buffer()), expected(&empty));
}
