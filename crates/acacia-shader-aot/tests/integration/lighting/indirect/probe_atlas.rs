//! The probe-volume atlas reaches the GPU texel for texel, and its table
//! byte for byte.

use acacia_gpu::api::{
    Buffer, BufferDescriptor, CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo,
};
use acacia_gpu::{
    BufferUsages, GpuDevice, Origin3d, TexelCopyBufferLayout, TextureAspect,
    COPY_BYTES_PER_ROW_ALIGNMENT,
};
use acacia_light3d::{
    ProbeVolume, ProbeVolumeAtlas, ProbeVolumeAtlasEntry, ProbeVolumeAtlasGpu, ProbeVolumeData,
    ProbeVolumeSample,
};
use glam::{Quat, Vec3};

/// A volume of `counts` probes whose values name the volume, probe and
/// block.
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
    let probes = (counts[0] * counts[1] * counts[2]) as usize;
    let samples: Vec<ProbeVolumeSample> = (0..probes)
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
    let data = ProbeVolumeData::from_samples(counts, &samples).unwrap();
    (volume, data)
}

fn pack(volumes: &[(ProbeVolume, ProbeVolumeData)]) -> ProbeVolumeAtlas {
    let entries: Vec<ProbeVolumeAtlasEntry<'_>> = volumes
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
    let size = atlas.texture().size();
    let row = size.width * 8;
    let padded = row.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("probe_atlas_readback"),
            size: u64::from(padded * size.height * size.depth_or_array_layers),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("probe_atlas_readback"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture: atlas.texture(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(size.height),
            },
        },
        size,
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    read(gpu, &buffer, submission)
        .chunks(padded as usize)
        .flat_map(|line| line[..row as usize].as_chunks::<2>().0.to_vec())
        .map(u16::from_le_bytes)
        .collect()
}

/// The table buffer's bytes.
fn table(gpu: &GpuDevice, atlas: &ProbeVolumeAtlasGpu) -> Vec<u8> {
    let buffer = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("probe_table_readback"),
            size: atlas.table().size(),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("probe_table_readback"),
    });
    encoder.copy_buffer_to_buffer(atlas.table(), 0, &buffer, 0, buffer.size());
    let submission = gpu.submit(encoder.finish()).unwrap();
    read(gpu, &buffer, submission)
}

fn extent(atlas: &ProbeVolumeAtlasGpu) -> [u32; 3] {
    let size = atlas.texture().size();
    [size.width, size.height, size.depth_or_array_layers]
}

#[test]
fn probe_atlas_uploads_every_volume_texel_and_the_table() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let volumes = [baked([3, 2, 4], 0, 1.0), baked([2, 5, 2], 3, 2.0)];
    let atlas = pack(&volumes);
    assert_eq!(atlas.extent(), [6, 5, 24]);
    let uploaded = ProbeVolumeAtlasGpu::new(&gpu, &atlas).unwrap();
    assert_eq!(extent(&uploaded), atlas.extent());
    assert_eq!(texels(&gpu, &uploaded), atlas.rgba16_float());
    assert_eq!(table(&gpu, &uploaded), bytemuck::bytes_of(atlas.table()));
}

#[test]
fn probe_atlas_upload_follows_the_volumes_as_they_change() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let empty = ProbeVolumeAtlas::empty();
    let mut uploaded = ProbeVolumeAtlasGpu::new(&gpu, &empty).unwrap();
    assert_eq!(extent(&uploaded), [2, 1, 4]);
    assert_eq!(texels(&gpu, &uploaded), empty.rgba16_float());

    let grown = pack(&[baked([4, 3, 2], 0, 1.0)]);
    uploaded.upload(&gpu, &grown).unwrap();
    assert_eq!(extent(&uploaded), [8, 3, 8]);
    assert_eq!(texels(&gpu, &uploaded), grown.rgba16_float());
    assert_eq!(table(&gpu, &uploaded), bytemuck::bytes_of(grown.table()));

    // A rebake at the same extent rewrites the texels in place.
    let rebaked = pack(&[baked([4, 3, 2], 0, 7.0)]);
    uploaded.upload(&gpu, &rebaked).unwrap();
    assert_eq!(extent(&uploaded), [8, 3, 8]);
    assert_eq!(texels(&gpu, &uploaded), rebaked.rgba16_float());

    uploaded.upload(&gpu, &empty).unwrap();
    assert_eq!(extent(&uploaded), [2, 1, 4]);
    assert_eq!(table(&gpu, &uploaded), bytemuck::bytes_of(empty.table()));
}
