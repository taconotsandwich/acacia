use acacia_gpu::GpuDevice;
use acacia_gpu::api::{Buffer, CommandEncoderDescriptor};
use acacia_light3d::{
    ProbeVolume, ProbeVolumeAtlas, ProbeVolumeAtlasEntry, ProbeVolumeAtlasGpu, ProbeVolumeData, ProbeVolumeSample,
};
use acacia_rhi::BufferDescriptor;
use acacia_rhi::BufferUsages;
use glam::{Quat, Vec3};

fn baked(counts: [u32; 3], priority: i32, id: f32) -> (ProbeVolume, ProbeVolumeData) {
    let mut volume = ProbeVolume::default().with_priority(priority);
    acacia_light3d::engine::set_probe_volume_size(
        &mut volume,
        Vec3::new((counts[0] - 1) as f32, (counts[1] - 1) as f32, (counts[2] - 1) as f32),
    )
    .unwrap();
    acacia_light3d::engine::set_probe_volume_spacing(&mut volume, 1.0).unwrap();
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
        acacia_light3d::engine::probe_volume_data_from_samples(counts, &samples).unwrap(),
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

fn bytes(gpu: &GpuDevice, source: &Buffer) -> Vec<u8> {
    let staging = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "probe_atlas_readback",
            source.size(),
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("probe_atlas_readback"),
    });
    encoder.copy_buffer_to_buffer(source, 0, &staging, 0, source.size());
    let after = gpu.submit(encoder.finish()).unwrap();
    pollster::block_on(gpu.read_buffer(&staging, 0..staging.size(), Some(after))).unwrap()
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
