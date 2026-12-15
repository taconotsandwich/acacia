use acacia_material::StylizedMaterial;

use super::*;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_get_stylized_texture(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    out_asset_id: IdOut<'_>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_asset_id.is_null() {
            return report("out_asset_id", ArgError::Null { len: None });
        }
        let Some(slot) = stylized_texture_slot_from_u8(slot) else {
            set_last_error("invalid stylized texture slot");
            return StatusCode::InvalidArgument;
        };

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            if store.get::<StylizedMaterial>(mat_id).is_none() {
                set_last_error("Stylized material not found in store");
                return StatusCode::InternalError;
            }
            let bytes = stylized_texture_slot(store, mat_id, slot)
                .map(|id| *id.uuid().as_bytes())
                .unwrap_or([0u8; 16]);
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
pub extern "C" fn acacia_material_set_stylized_texture(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    asset_id_ptr: IdIn<'_>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let Some(slot) = stylized_texture_slot_from_u8(slot) else {
            set_last_error("invalid stylized texture slot");
            return StatusCode::InvalidArgument;
        };
        let texture = match required(asset_id_ptr) {
            Ok(bytes) => optional_asset_id(bytes),
            Err(err) => return report("asset_id_ptr", err),
        };

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if !set_stylized_texture_slot(store, mat_id, slot, texture) {
                set_last_error("Stylized material not found in store");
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

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_get_stylized_color(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    out_r: Out<'_, f32>,
    out_g: Out<'_, f32>,
    out_b: Out<'_, f32>,
    out_a: Out<'_, f32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_r.is_null() {
            return report("out_r", ArgError::Null { len: None });
        }
        if out_g.is_null() {
            return report("out_g", ArgError::Null { len: None });
        }
        if out_b.is_null() {
            return report("out_b", ArgError::Null { len: None });
        }
        if out_a.is_null() {
            return report("out_a", ArgError::Null { len: None });
        }
        let Some(slot) = stylized_color_slot_from_u8(slot) else {
            set_last_error("invalid stylized color slot");
            return StatusCode::InvalidArgument;
        };

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(color) = stylized_color_slot(store, mat_id, slot) else {
                set_last_error("Stylized material not found in store");
                return StatusCode::InternalError;
            };
            out_r.write(color[0]);
            out_g.write(color[1]);
            out_b.write(color[2]);
            out_a.write(color[3]);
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
pub extern "C" fn acacia_material_set_stylized_color(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let Some(slot) = stylized_color_slot_from_u8(slot) else {
            set_last_error("invalid stylized color slot");
            return StatusCode::InvalidArgument;
        };

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if !set_stylized_color_slot(store, mat_id, slot, [r, g, b, a]) {
                set_last_error("Stylized material not found in store");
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

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_get_stylized_scalar(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    out_value: Out<'_, f32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        let Some(slot) = stylized_scalar_slot_from_u8(slot) else {
            set_last_error("invalid stylized scalar slot");
            return StatusCode::InvalidArgument;
        };

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(value) = stylized_scalar_slot(store, mat_id, slot) else {
                set_last_error("Stylized material not found in store");
                return StatusCode::InternalError;
            };
            out_value.write(value);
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
pub extern "C" fn acacia_material_set_stylized_scalar(id_lo: u64, id_hi: u64, slot: u8, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let Some(slot) = stylized_scalar_slot_from_u8(slot) else {
            set_last_error("invalid stylized scalar slot");
            return StatusCode::InvalidArgument;
        };

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if !set_stylized_scalar_slot(store, mat_id, slot, value) {
                set_last_error("Stylized material not found in store");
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

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_get_stylized_double_sided(
    id_lo: u64,
    id_hi: u64,
    out_value: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(mat) = store.get::<StylizedMaterial>(mat_id) else {
                set_last_error("Stylized material not found in store");
                return StatusCode::InternalError;
            };
            out_value.write(u8::from(mat.double_sided));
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
pub extern "C" fn acacia_material_set_stylized_double_sided(id_lo: u64, id_hi: u64, value: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) else {
                set_last_error("Stylized material not found in store");
                return StatusCode::InternalError;
            };
            mat.double_sided = value != 0;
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
