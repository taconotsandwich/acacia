use acacia_core::AssetRef;
use acacia_image::Texture;
use acacia_material::{
    AuthoredMaterialOverrideStore, AuthoredMaterialPropertyKind, AuthoredMaterialStore,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::StatusCode;

use super::{asset_id_from_ptr, material_id_from_halves};

/// # Safety
///
/// `words` must point to `word_count` readable `u32` values when `word_count` is nonzero.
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
    let Some(kind) = AuthoredMaterialPropertyKind::from_u8(kind) else {
        set_last_error("invalid authored material property kind");
        return StatusCode::InvalidArgument;
    };
    let Some(expected_words) = kind.uniform_word_count() else {
        set_last_error("texture properties must use the texture override API");
        return StatusCode::InvalidArgument;
    };
    if word_count != expected_words || (word_count > 0 && words.is_null()) {
        set_last_error("authored material uniform word count does not match its value kind");
        return StatusCode::InvalidArgument;
    }
    let words = unsafe { std::slice::from_raw_parts(words, word_count) };
    let material = material_id_from_halves(id_lo, id_hi);

    write_world(|world| {
        if let Some(assets) = world.get_resource::<AuthoredMaterialStore>() {
            if let Some(asset) = assets.get(material) {
                if let Err(error) = asset.validate_property(binding_signature, property_key, kind) {
                    set_last_error(&error);
                    return StatusCode::InvalidArgument;
                }
            }
        }
        let Some(overrides) = world.get_resource_mut::<AuthoredMaterialOverrideStore>() else {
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
}

/// # Safety
///
/// `out_words` must point to `word_count` writable `u32` values when `word_count` is nonzero.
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
    let Some(kind) = AuthoredMaterialPropertyKind::from_u8(kind) else {
        set_last_error("invalid authored material property kind");
        return StatusCode::InvalidArgument;
    };
    let Some(expected_words) = kind.uniform_word_count() else {
        set_last_error("texture properties must use the texture override API");
        return StatusCode::InvalidArgument;
    };
    if word_count != expected_words || (word_count > 0 && out_words.is_null()) {
        set_last_error("authored material uniform word count does not match its value kind");
        return StatusCode::InvalidArgument;
    }
    let material = material_id_from_halves(id_lo, id_hi);

    read_world(|world| {
        let assets = world.get_resource::<AuthoredMaterialStore>();
        if let Some(asset) = assets.as_ref().and_then(|store| store.get(material)) {
            if let Err(error) = asset.validate_property(binding_signature, property_key, kind) {
                set_last_error(&error);
                return StatusCode::InvalidArgument;
            }
        }
        if let Some(store) = world.get_resource::<AuthoredMaterialOverrideStore>() {
            if let Some(words) = store
                .get(material)
                .filter(|set| set.binding_signature() == binding_signature)
                .and_then(|set| set.uniform(property_key, kind))
            {
                unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), out_words, words.len()) };
                return StatusCode::Ok;
            }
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
                unsafe { std::ptr::copy_nonoverlapping(words.as_ptr(), out_words, words.len()) };
                StatusCode::Ok
            }
            Err(error) => {
                set_last_error(&error);
                StatusCode::InvalidArgument
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

/// # Safety
///
/// `asset_id` must point to a readable 16-byte UUID. An all-zero UUID clears the texture.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_project_material_set_texture(
    id_lo: u64,
    id_hi: u64,
    binding_signature: u64,
    property_key: u64,
    asset_id: *const u8,
) -> StatusCode {
    let texture = match unsafe { asset_id_from_ptr(asset_id) } {
        Ok(Some(id)) => AssetRef::<Texture>::new(id),
        Ok(None) => AssetRef::nil(),
        Err(status) => {
            set_last_error("null texture asset ID pointer");
            return status;
        }
    };
    let material = material_id_from_halves(id_lo, id_hi);

    write_world(|world| {
        if let Some(assets) = world.get_resource::<AuthoredMaterialStore>() {
            if let Some(asset) = assets.get(material) {
                if let Err(error) = asset.validate_property(
                    binding_signature,
                    property_key,
                    AuthoredMaterialPropertyKind::Texture2d,
                ) {
                    set_last_error(&error);
                    return StatusCode::InvalidArgument;
                }
            }
        }
        let Some(overrides) = world.get_resource_mut::<AuthoredMaterialOverrideStore>() else {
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
}

/// # Safety
///
/// `out_asset_id` must point to 16 writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_project_material_get_texture(
    id_lo: u64,
    id_hi: u64,
    binding_signature: u64,
    property_key: u64,
    out_asset_id: *mut u8,
) -> StatusCode {
    if out_asset_id.is_null() {
        set_last_error("null texture asset ID output pointer");
        return StatusCode::InvalidArgument;
    }
    let material = material_id_from_halves(id_lo, id_hi);

    read_world(|world| {
        let assets = world.get_resource::<AuthoredMaterialStore>();
        if let Some(asset) = assets.as_ref().and_then(|store| store.get(material)) {
            if let Err(error) = asset.validate_property(
                binding_signature,
                property_key,
                AuthoredMaterialPropertyKind::Texture2d,
            ) {
                set_last_error(&error);
                return StatusCode::InvalidArgument;
            }
        }
        let override_texture = world
            .get_resource::<AuthoredMaterialOverrideStore>()
            .and_then(|store| {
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
                    set_last_error(&error);
                    return StatusCode::InvalidArgument;
                }
            }
        };
        let bytes = texture.to_bytes();
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_asset_id, bytes.len()) };
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_project_material_clear_overrides(
    id_lo: u64,
    id_hi: u64,
    binding_signature: u64,
) -> StatusCode {
    let material = material_id_from_halves(id_lo, id_hi);
    write_world(|world| {
        let Some(overrides) = world.get_resource_mut::<AuthoredMaterialOverrideStore>() else {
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
}
