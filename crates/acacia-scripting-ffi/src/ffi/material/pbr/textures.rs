use acacia_core::AssetId;
use acacia_image::Texture;
use acacia_loader::Handle;

fn write_texture_words(texture: Option<&Handle<Texture>>, words: &mut [u32]) {
    let bytes = texture
        .map(|texture| *texture.id().uuid().as_bytes())
        .unwrap_or([0; 16]);
    for (word, bytes) in words.iter_mut().zip(bytes.as_chunks::<4>().0.iter()) {
        *word = u32::from_be_bytes(*bytes);
    }
}

fn read_texture_words(words: &[u32]) -> Option<Handle<Texture>> {
    let mut bytes = [0; 16];
    for (bytes, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        bytes.copy_from_slice(&word.to_be_bytes());
    }
    (!bytes.iter().all(|byte| *byte == 0))
        .then(|| Handle::new(AssetId::from_uuid(uuid::Uuid::from_bytes(bytes))))
}

fn write_samplers(samplers: &[acacia_material::TextureSampler; 10], words: &mut [u32]) {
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

fn read_samplers(words: &[u32]) -> Option<[acacia_material::TextureSampler; 10]> {
    use acacia_material::{SamplerFilter, SamplerWrap, TextureSampler};
    fn wrap(value: u32) -> Option<SamplerWrap> {
        match value {
            0 => Some(SamplerWrap::Repeat),
            1 => Some(SamplerWrap::Clamp),
            2 => Some(SamplerWrap::Mirror),
            _ => None,
        }
    }
    fn filter(value: u32) -> Option<SamplerFilter> {
        match value {
            0 => Some(SamplerFilter::Linear),
            1 => Some(SamplerFilter::Nearest),
            _ => None,
        }
    }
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

include!("../../../../../../bindings/output/pbr_slots.rs");
