use acacia_render::material::{MaterialPropertyKind, MaterialShader};
use acacia_value::Value;

pub(super) fn pack_material_uniforms(
    shader: &MaterialShader,
    instance: Option<&acacia_render::material::MaterialInstance>,
    overrides: &[(String, Value)],
) -> Result<Vec<u8>, String> {
    let size = shader.uniform_size as usize;
    if size == 0 {
        return Ok(Vec::new());
    }
    let word_len = size.div_ceil(4);
    let mut words = vec![0u32; word_len];
    if let Some(instance) = instance
        && acacia_render::engine::material_instance_uniform_words(instance).len() == word_len
    {
        words.copy_from_slice(acacia_render::engine::material_instance_uniform_words(instance));
    } else {
        for prop in &shader.properties {
            write_uniform_word_property(&mut words, prop, &prop.default)?;
        }
    }
    for (name, value) in overrides {
        if let Some(prop) = shader.properties.iter().find(|p| p.name == *name)
            && prop.kind != MaterialPropertyKind::Texture
        {
            write_uniform_word_property(&mut words, prop, value)?;
        }
    }
    let mut bytes = bytemuck::cast_slice(&shader.linear_uniform_words(&words)).to_vec();
    bytes.truncate(size);
    Ok(bytes)
}

fn write_uniform_word_property(
    words: &mut [u32],
    prop: &acacia_render::material::MaterialProperty,
    value: &Value,
) -> Result<(), String> {
    if prop.kind == MaterialPropertyKind::Texture {
        return Ok(());
    }
    if !prop.offset.is_multiple_of(4) {
        return Ok(());
    }
    let word_offset = (prop.offset / 4) as usize;
    let Ok((packed, count)) = prop.kind.pack_uniform_words(value) else {
        return Ok(());
    };
    if word_offset + count <= words.len() {
        words[word_offset..word_offset + count].copy_from_slice(&packed[..count]);
    }
    Ok(())
}
