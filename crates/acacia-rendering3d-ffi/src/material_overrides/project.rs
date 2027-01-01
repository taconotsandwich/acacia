//! What a generated project material class reads: the drawn value of a
//! property, its override or else the material's own.

use acacia_core::{Entity, TextureRef};
use acacia_ffi_abi::{ArgError, Out, copy_exact, out_slice};
use acacia_material::AuthoredMaterialStore;
use acacia_render::material::MaterialPropertyKind;
use acacia_render3d::engine::{MaterialBindingLayouts, MaterialOverrideValue, material_property_key_from_bits};
use acacia_rendering_ffi::rendering_error::rendering_call;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::with_alive_entity;
use acacia_scripting_core::types::FfiTextureRef;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::{observed_material, observed_value, uniform_kind};

fn not_loaded() -> StatusCode {
    set_last_error("the renderer's material has not loaded");
    StatusCode::InternalError
}

/// # Safety
///
/// `out_words` points to `word_count` writable `u32` slots, or `word_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_project_material_get_uniform(
    entity: FfiEntity,
    key: u64,
    kind: u8,
    out_words: *mut u32,
    word_count: usize,
) -> StatusCode {
    rendering_call(|| {
        let kind = match uniform_kind(kind, word_count) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `out_words` as `word_count` writable u32 slots.
        let out_words = match unsafe { out_slice(out_words, word_count) } {
            Ok(out) => out,
            Err(err) => return report("out_words", err),
        };
        let words = with_alive_entity(Entity::from(entity), |world, entity| {
            if let Some(MaterialOverrideValue::Uniform { words, .. }) = observed_value(world, entity, key, kind)? {
                return Ok(words);
            }
            let material = observed_material(world, entity)?;
            world
                .get_resource::<MaterialBindingLayouts>()
                .and_then(|layouts| layouts.material_value(material, material_property_key_from_bits(key)))
                .ok_or_else(not_loaded)
        });
        match words {
            Ok(words) => {
                let _ = copy_exact(out_words, &words[..word_count]);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// `out_texture` is the empty reference where the material names no texture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_project_material_get_texture(
    entity: FfiEntity,
    key: u64,
    out_texture: Out<'_, FfiTextureRef>,
) -> StatusCode {
    rendering_call(|| {
        if out_texture.is_null() {
            return report("out_texture", ArgError::Null { len: None });
        }
        let texture = with_alive_entity(Entity::from(entity), |world, entity| {
            let value = observed_value(world, entity, key, MaterialPropertyKind::Texture)?;
            if let Some(MaterialOverrideValue::Texture(texture)) = value {
                return Ok(texture);
            }
            let material = observed_material(world, entity)?;
            let store = world.get_resource::<AuthoredMaterialStore>();
            let asset = store
                .as_ref()
                .and_then(|store| store.get(material))
                .ok_or_else(not_loaded)?;
            let own = asset
                .texture_index(key)
                .map(|index| acacia_render::engine::material_instance_textures(&asset.instance)[index].texture);
            Ok(own.map_or_else(TextureRef::nil, TextureRef::from))
        });
        match texture {
            Ok(texture) => {
                out_texture.write(FfiTextureRef::from(texture));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}
