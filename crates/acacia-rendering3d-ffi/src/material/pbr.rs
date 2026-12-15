use super::*;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_create_pbr(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    metallic: f32,
    roughness: f32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if store.contains(mat_id) {
                set_last_error("material already exists");
                return StatusCode::AlreadyExists;
            }
            store.insert(
                mat_id,
                PbrMaterial {
                    base_color: acacia_core::Color::new(r, g, b, a),
                    metallic,
                    roughness,
                    ..Default::default()
                },
            );
            StatusCode::Ok
        }) {
            Some(Some(status)) => status,
            Some(None) => {
                set_last_error("MaterialStore resource not found");
                StatusCode::InternalError
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_get_base_texture(id_lo: u64, id_hi: u64, out_asset_id: IdOut<'_>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_asset_id.is_null() {
            return report("out_asset_id", ArgError::Null { len: None });
        }

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(texture) = material_base_texture(store, mat_id) else {
                set_last_error("material not found in store");
                return StatusCode::InternalError;
            };
            let bytes = texture.map(|id| *id.uuid().as_bytes()).unwrap_or([0u8; 16]);
            out_asset_id.write(bytes);
            StatusCode::Ok
        }) {
            Some(Some(status)) => status,
            Some(None) => {
                set_last_error("MaterialStore resource not found");
                StatusCode::InternalError
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// An all-zero `asset_id_ptr` clears the texture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_set_base_texture(id_lo: u64, id_hi: u64, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let texture = match required(asset_id_ptr) {
            Ok(bytes) => optional_asset_id(bytes),
            Err(err) => return report("asset_id_ptr", err),
        };

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if !set_material_base_texture(store, mat_id, texture) {
                set_last_error("material not found in store");
                return StatusCode::InternalError;
            }
            StatusCode::Ok
        }) {
            Some(Some(status)) => status,
            Some(None) => {
                set_last_error("MaterialStore resource not found");
                StatusCode::InternalError
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[path = "pbr/textures.rs"]
mod textures;
pub(super) use textures::{read_slot, slot_word_count, write_slot};
