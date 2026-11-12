use crate::lighting::direct::scene::LitScene;
use acacia_asset::{AssetGroupCompressionV1, encode_asset_group_v1};
use acacia_core::{Asset, AssetId};
use acacia_ecs::{Entity, GlobalTransform3D};
use acacia_gpu::{GpuDevice, api};
use acacia_light3d::{
    EnvironmentLighting, IblPrefilteredEnv, PREFILTER_BASE_SIZE, PREFILTER_MIP_COUNT,
    ReflectionProbe, ReflectionProbeData,
};
use acacia_loader::binary_catalog::{BinaryCatalog, generate_catalog};
use acacia_loader::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId};
use acacia_loader::provider::PackedMemoryProvider;
use acacia_loader::{AssetServer, Handle};
use acacia_node::NodeInstanceSource;
use glam::Vec3;
use std::time::{Duration, Instant};

pub(super) struct ProbeAsset {
    pub entity: Entity,
    pub handle: Handle<ReflectionProbeData>,
}

pub(super) fn cube(face_size: u32, mip_colors: &[[Vec3; 6]]) -> ReflectionProbeData {
    let mut channels = Vec::new();
    for (mip, colors) in mip_colors.iter().enumerate() {
        let edge = face_size >> mip;
        for color in colors {
            let rgba = [color.x, color.y, color.z, 1.0].map(|v| half::f16::from_f32(v).to_bits());
            channels.extend(rgba.repeat((edge * edge) as usize));
        }
    }
    ReflectionProbeData::new(face_size, mip_colors.len() as u32, channels).unwrap()
}

pub(super) fn solid(color: Vec3) -> ReflectionProbeData {
    cube(1, &[[color; 6]])
}

pub(super) fn packed_probes(
    scene: &mut LitScene,
    data: Vec<ReflectionProbeData>,
    source_by_id: bool,
) -> Vec<ProbeAsset> {
    let source_path = "project://assets/reflection-room.acacianode";
    let nodes: Vec<_> = (0..data.len())
        .map(|index| {
            format!("c2202ef2-685e-4a2f-9bc1-{index:012x}")
                .parse()
                .unwrap()
        })
        .collect();
    let keys: Vec<_> = nodes
        .iter()
        .map(|node| {
            ReflectionProbeData::baked_path(std::path::Path::new(source_path), *node)
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let payloads: Vec<_> = data
        .iter()
        .map(ReflectionProbeData::encode)
        .collect::<Result<_, _>>()
        .unwrap();
    let (scene_id, handles) =
        packed_assets::<ReflectionProbeData>(scene, source_path, &keys, &payloads, 17);
    for (handle, data) in handles.iter().zip(&data) {
        assert_eq!(
            handle.get().as_deref(),
            Some(data),
            "native cube loads from its packed catalog"
        );
    }
    NodeInstanceSource::register(scene.world_mut());
    nodes
        .into_iter()
        .zip(handles)
        .map(|(node, handle)| {
            let entity = scene.spawn(ReflectionProbe::default(), GlobalTransform3D::default());
            scene.world_mut().add_component(
                entity,
                NodeInstanceSource {
                    asset_id: source_by_id.then_some(scene_id),
                    source_path: if source_by_id {
                        String::new()
                    } else {
                        source_path.into()
                    },
                    source_node: node,
                    instance_root: entity,
                },
            );
            ProbeAsset { entity, handle }
        })
        .collect()
}

pub(super) fn install_packed_assets<T: Asset>(
    scene: &mut LitScene,
    source_path: &str,
    keys: &[String],
    payloads: &[Vec<u8>],
    group_id: u32,
) -> AssetId {
    assert_eq!(keys.len(), payloads.len());
    let scene_id = AssetId::new();
    let ids: Vec<_> = payloads.iter().map(|_| AssetId::new()).collect();
    let inputs: Vec<_> = ids
        .iter()
        .copied()
        .zip(payloads.iter().map(Vec::as_slice))
        .collect();
    let encoded = encode_asset_group_v1(AssetGroupCompressionV1::None, &inputs).unwrap();
    let group = GroupDescriptor {
        id: GroupId(group_id),
        file: format!("lighting-{group_id}.bin"),
        compression: Compression::None,
        always_loaded: false,
    };
    let mut entries: Vec<_> = ids
        .iter()
        .zip(encoded.records())
        .zip(keys)
        .enumerate()
        .map(|(index, ((id, record), key))| CatalogEntry {
            asset_id: *id,
            type_name: T::TYPE_NAME.into(),
            content_group: group.id,
            offset: record.offset,
            compressed_size: record.compressed_size,
            uncompressed_size: payloads[index].len() as u32,
            dependencies: Vec::new(),
            keys: vec![key.clone()],
            labels: Vec::new(),
        })
        .collect();
    // ID-only instances resolve their scene's canonical key through this row.
    entries.push(CatalogEntry {
        asset_id: scene_id,
        type_name: "acacia.node.nodeasset".into(),
        content_group: group.id,
        offset: 0,
        compressed_size: 0,
        uncompressed_size: 0,
        dependencies: Vec::new(),
        keys: vec![source_path.into()],
        labels: Vec::new(),
    });
    let catalog = BinaryCatalog::from_bytes(
        &generate_catalog(&entries, core::slice::from_ref(&group)).unwrap(),
    )
    .unwrap();
    let mut provider = PackedMemoryProvider::new();
    provider.insert_group(&group.file, encoded.into_bytes());
    let server = scene.world_mut().resource_mut::<AssetServer>();
    server.add_catalog(catalog);
    server.add_provider(provider);
    scene_id
}

pub(super) fn packed_assets<T: Asset>(
    scene: &mut LitScene,
    source_path: &str,
    keys: &[String],
    payloads: &[Vec<u8>],
    group_id: u32,
) -> (AssetId, Vec<Handle<T>>) {
    let scene_id = install_packed_assets::<T>(scene, source_path, keys, payloads, group_id);
    let server = scene.world_mut().resource_mut::<AssetServer>();
    let handles: Vec<_> = keys
        .iter()
        .map(|key| server.load_key::<T>(key).unwrap())
        .collect();
    let deadline = Instant::now() + Duration::from_secs(5);
    while handles.iter().any(|handle| handle.get().is_none()) && Instant::now() < deadline {
        server.process_dependencies();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(handles.iter().all(|handle| handle.get().is_some()));
    (scene_id, handles)
}

pub(crate) fn sky(gpu: &GpuDevice, color: Vec3) -> EnvironmentLighting {
    let texture = gpu
        .create_texture(&api::TextureDescriptor {
            label: Some("reflection fixture sky"),
            size: api::Extent3d {
                width: PREFILTER_BASE_SIZE,
                height: PREFILTER_BASE_SIZE,
                depth_or_array_layers: 6,
            },
            mip_level_count: PREFILTER_MIP_COUNT,
            sample_count: 1,
            dimension: api::TextureDimension::D2,
            format: api::TextureFormat::Rgba16Float,
            usage: api::TextureUsages::TEXTURE_BINDING | api::TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .unwrap();
    fill_sky(gpu, &texture, color);
    let view = texture.create_view(&api::TextureViewDescriptor {
        dimension: Some(api::TextureViewDimension::Cube),
        ..Default::default()
    });
    let sampler = gpu
        .create_sampler(&api::SamplerDescriptor {
            mag_filter: api::FilterMode::Linear,
            min_filter: api::FilterMode::Linear,
            mipmap_filter: api::MipmapFilterMode::Linear,
            ..Default::default()
        })
        .unwrap();
    EnvironmentLighting {
        cube: IblPrefilteredEnv {
            texture,
            view,
            sampler,
        },
        sh: gpu
            .create_buffer_init(&api::BufferInitDescriptor {
                label: Some("reflection fixture zero diffuse"),
                contents: &[0; 144],
                usage: api::BufferUsages::UNIFORM,
            })
            .unwrap(),
        version: 1,
    }
}

pub(super) fn fill_sky(gpu: &GpuDevice, texture: &api::Texture, color: Vec3) {
    for mip in 0..PREFILTER_MIP_COUNT {
        let edge = PREFILTER_BASE_SIZE >> mip;
        let pixel = [color.x, color.y, color.z, 1.0].map(|v| half::f16::from_f32(v).to_bits());
        let data = pixel.repeat((edge * edge * 6) as usize);
        gpu.write_texture(
            api::TexelCopyTextureInfo {
                texture,
                mip_level: mip,
                origin: api::Origin3d { x: 0, y: 0, z: 0 },
                aspect: api::TextureAspect::All,
            },
            bytemuck::cast_slice(&data),
            api::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(edge * 8),
                rows_per_image: Some(edge),
            },
            api::Extent3d {
                width: edge,
                height: edge,
                depth_or_array_layers: 6,
            },
        )
        .unwrap();
    }
}
