use acacia_core::AssetRef;
use acacia_ffi_abi::{ArgError, IdIn, IdOut, copy_truncating, out_slice, required, slice};
use acacia_image::Texture;
use acacia_material::{AuthoredMaterialOverrideStore, AuthoredMaterialStore};
use acacia_render::material::MaterialPropertyKind;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{StatusCode, report};

use super::{material_id_from_halves, optional_asset_id};

/// # Safety
///
/// `words` points to `word_count` readable `u32` values, or `word_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_project_material_set_uniform(
    id_lo: u64,
    id_hi: u64,
    binding_signature: u64,
    property_key: u64,
    kind: u8,
    words: *const u32,
    word_count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(kind) = MaterialPropertyKind::from_u8(kind) else {
            set_last_error("invalid authored material property kind");
            return StatusCode::InvalidArgument;
        };
        let Some(expected_words) = kind.uniform_word_count() else {
            set_last_error("texture properties must use the texture override API");
            return StatusCode::InvalidArgument;
        };
        // SAFETY: C# passes `words` as `word_count` readable u32 values.
        let words = match unsafe { slice(words, word_count) } {
            Ok(words) => words,
            Err(err) => return report("words", err),
        };
        if words.len() != expected_words {
            set_last_error("authored material uniform word count does not match its value kind");
            return StatusCode::InvalidArgument;
        }
        let material = material_id_from_halves(id_lo, id_hi);

        write_world(|world| {
            if let Some(assets) = world.get_resource::<AuthoredMaterialStore>()
                && let Some(asset) = assets.get(material)
                && let Err(error) = asset.validate_property(binding_signature, property_key, kind)
            {
                set_last_error(&error.to_string());
                return StatusCode::InvalidArgument;
            }
            let Some(mut overrides) = world.get_resource_mut::<AuthoredMaterialOverrideStore>() else {
                set_last_error("AuthoredMaterialOverrideStore resource not found");
                return StatusCode::InternalError;
            };
            match overrides.set_uniform(material, binding_signature, property_key, kind, words) {
                Ok(_) => StatusCode::Ok,
                Err(error) => {
                    set_last_error(error);
                    StatusCode::InvalidArgument
                }
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// # Safety
///
/// `out_words` points to `word_count` writable `u32` slots, or `word_count` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_project_material_get_uniform(
    id_lo: u64,
    id_hi: u64,
    binding_signature: u64,
    property_key: u64,
    kind: u8,
    out_words: *mut u32,
    word_count: usize,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(kind) = MaterialPropertyKind::from_u8(kind) else {
            set_last_error("invalid authored material property kind");
            return StatusCode::InvalidArgument;
        };
        let Some(expected_words) = kind.uniform_word_count() else {
            set_last_error("texture properties must use the texture override API");
            return StatusCode::InvalidArgument;
        };
        // SAFETY: C# passes `out_words` as `word_count` writable u32 slots.
        let out_words = match unsafe { out_slice(out_words, word_count) } {
            Ok(out) => out,
            Err(err) => return report("out_words", err),
        };
        if out_words.len() != expected_words {
            set_last_error("authored material uniform word count does not match its value kind");
            return StatusCode::InvalidArgument;
        }
        let material = material_id_from_halves(id_lo, id_hi);

        read_world(|world| {
            let assets = world.get_resource::<AuthoredMaterialStore>();
            if let Some(asset) = assets.as_ref().and_then(|store| store.get(material))
                && let Err(error) = asset.validate_property(binding_signature, property_key, kind)
            {
                set_last_error(&error.to_string());
                return StatusCode::InvalidArgument;
            }
            if let Some(store) = world.get_resource::<AuthoredMaterialOverrideStore>()
                && let Some((words, count)) = store
                    .get(material)
                    .filter(|set| set.binding_signature() == binding_signature)
                    .and_then(|set| set.uniform_words(property_key, kind))
            {
                let _ = copy_truncating(out_words, &words[..count]);
                return StatusCode::Ok;
            }
            let Some(assets) = assets else {
                set_last_error("AuthoredMaterialStore resource not found");
                return StatusCode::InternalError;
            };
            let Some(asset) = assets.get(material) else {
                set_last_error("authored material is not loaded");
                return StatusCode::InternalError;
            };
            match asset.uniform(binding_signature, property_key, kind) {
                Ok(words) => {
                    let _ = copy_truncating(out_words, words);
                    StatusCode::Ok
                }
                Err(error) => {
                    set_last_error(&error.to_string());
                    StatusCode::InvalidArgument
                }
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// An all-zero `asset_id` clears the texture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_project_material_set_texture(
    id_lo: u64,
    id_hi: u64,
    binding_signature: u64,
    property_key: u64,
    asset_id: IdIn<'_>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let texture = match required(asset_id).map(optional_asset_id) {
            Ok(Some(id)) => AssetRef::<Texture>::new(id),
            Ok(None) => AssetRef::nil(),
            Err(err) => return report("asset_id", err),
        };
        let material = material_id_from_halves(id_lo, id_hi);

        write_world(|world| {
            if let Some(assets) = world.get_resource::<AuthoredMaterialStore>()
                && let Some(asset) = assets.get(material)
                && let Err(error) =
                    asset.validate_property(binding_signature, property_key, MaterialPropertyKind::Texture)
            {
                set_last_error(&error.to_string());
                return StatusCode::InvalidArgument;
            }
            let Some(mut overrides) = world.get_resource_mut::<AuthoredMaterialOverrideStore>() else {
                set_last_error("AuthoredMaterialOverrideStore resource not found");
                return StatusCode::InternalError;
            };
            match overrides.set_texture(material, binding_signature, property_key, texture) {
                Ok(_) => StatusCode::Ok,
                Err(error) => {
                    set_last_error(error);
                    StatusCode::InvalidArgument
                }
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_project_material_get_texture(
    id_lo: u64,
    id_hi: u64,
    binding_signature: u64,
    property_key: u64,
    out_asset_id: IdOut<'_>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_asset_id.is_null() {
            return report("out_asset_id", ArgError::Null { len: None });
        }
        let material = material_id_from_halves(id_lo, id_hi);

        read_world(|world| {
            let assets = world.get_resource::<AuthoredMaterialStore>();
            if let Some(asset) = assets.as_ref().and_then(|store| store.get(material))
                && let Err(error) =
                    asset.validate_property(binding_signature, property_key, MaterialPropertyKind::Texture)
            {
                set_last_error(&error.to_string());
                return StatusCode::InvalidArgument;
            }
            let override_texture = world.get_resource::<AuthoredMaterialOverrideStore>().and_then(|store| {
                store
                    .get(material)
                    .filter(|set| set.binding_signature() == binding_signature)
                    .and_then(|set| set.texture(property_key))
            });
            let texture = if let Some(texture) = override_texture {
                texture
            } else {
                let Some(assets) = assets else {
                    set_last_error("AuthoredMaterialStore resource not found");
                    return StatusCode::InternalError;
                };
                let Some(asset) = assets.get(material) else {
                    set_last_error("authored material is not loaded");
                    return StatusCode::InternalError;
                };
                match asset.texture(binding_signature, property_key) {
                    Ok(texture) => texture,
                    Err(error) => {
                        set_last_error(&error.to_string());
                        return StatusCode::InvalidArgument;
                    }
                }
            };
            out_asset_id.write(*acacia_core::engine::asset_id_as_bytes(&texture.id()));
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_project_material_clear_overrides(
    id_lo: u64,
    id_hi: u64,
    binding_signature: u64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let material = material_id_from_halves(id_lo, id_hi);
        write_world(|world| {
            let Some(mut overrides) = world.get_resource_mut::<AuthoredMaterialOverrideStore>() else {
                set_last_error("AuthoredMaterialOverrideStore resource not found");
                return StatusCode::InternalError;
            };
            match overrides.clear(material, binding_signature) {
                Ok(_) => StatusCode::Ok,
                Err(error) => {
                    set_last_error(error);
                    StatusCode::InvalidArgument
                }
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
