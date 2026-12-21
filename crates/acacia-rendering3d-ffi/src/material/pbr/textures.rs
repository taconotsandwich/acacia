use acacia_core::{Asset, AssetId};
use acacia_loader::Handle;

fn write_asset_words<T: Asset>(texture: Option<&Handle<T>>, words: &mut [u32]) {
    let bytes = texture
        .map(|texture| *texture.id().value().as_bytes())
        .unwrap_or([0; 16]);
    for (word, bytes) in words.iter_mut().zip(bytes.as_chunks::<4>().0.iter()) {
        *word = u32::from_be_bytes(*bytes);
    }
}

fn read_asset_words<T: Asset>(words: &[u32]) -> Option<Handle<T>> {
    let mut bytes = [0; 16];
    for (bytes, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        bytes.copy_from_slice(&word.to_be_bytes());
    }
    (!bytes.iter().all(|byte| *byte == 0)).then(|| Handle::new(AssetId::from_uuid(uuid::Uuid::from_bytes(bytes))))
}

fn write_samplers(samplers: &[acacia_render::material::TextureSampler; 10], words: &mut [u32]) {
    for (sampler, words) in samplers.iter().zip(words.as_chunks_mut::<5>().0.iter_mut()) {
        words.copy_from_slice(&[
            sampler.wrap_u as u32,
            sampler.wrap_v as u32,
            sampler.mag as u32,
            sampler.min as u32,
            sampler.mip as u32,
        ]);
    }
}

fn read_samplers(words: &[u32]) -> Option<[acacia_render::material::TextureSampler; 10]> {
    use acacia_core::{FilterMode, TextureWrapMode};
    use acacia_render::material::TextureSampler;
    let wrap = |value: u32| {
        u8::try_from(value)
            .ok()
            .and_then(acacia_core::engine::texture_wrap_mode_from_u8)
    };
    let filter = |value: u32| {
        u8::try_from(value)
            .ok()
            .and_then(acacia_core::engine::filter_mode_from_u8)
    };
    let mut samplers = [TextureSampler::default(); 10];
    for (sampler, words) in samplers.iter_mut().zip(words.as_chunks::<5>().0.iter()) {
        *sampler = TextureSampler {
            wrap_u: wrap(words[0])?,
            wrap_v: wrap(words[1])?,
            mag: filter(words[2])?,
            min: filter(words[3])?,
            mip: filter(words[4])?,
        };
    }
    Some(samplers)
}

include!("../../../../../bindings/output/pbr_slots.rs");
