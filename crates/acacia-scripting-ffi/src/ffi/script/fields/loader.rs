use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::StatusCode;

use super::register_field_blob_layout;

/// Load the strict `field_map.bin` + `behavior_manifest.json` pair and store it
/// as a `FieldMapResource`.
///
/// Called during engine init before scripts are attached. The resource is
/// used by `acacia_script_attach` to convert pending TOML field data from
/// scene load into field blobs.
///
/// # Safety
///
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_field_map_load(path_ptr: *const u8, path_len: i32) -> StatusCode {
    if path_ptr.is_null() || path_len < 0 {
        set_last_error("invalid path pointer or length");
        return StatusCode::InvalidArgument;
    }

    let path_str = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(path_ptr, path_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("path is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let path = std::path::Path::new(path_str);
    let Some(scripts_dir) = path.parent() else {
        set_last_error("field_map path has no parent directory");
        return StatusCode::InvalidArgument;
    };
    let field_map_bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) => {
            set_last_error(&format!("failed to load field_map: {e}"));
            return StatusCode::InternalError;
        }
    };
    let behavior_manifest_path = scripts_dir.join("behavior_manifest.json");
    let behavior_manifest_bytes = match std::fs::read(&behavior_manifest_path) {
        Ok(bytes) => bytes,
        Err(e) => {
            set_last_error(&format!(
                "failed to load paired behavior manifest {}: {e}",
                behavior_manifest_path.display()
            ));
            return StatusCode::InternalError;
        }
    };
    let fmr = match acacia_scripting_core::field_map::parse_named_field_map(
        &field_map_bytes,
        &behavior_manifest_bytes,
    ) {
        Ok(resource) => resource,
        Err(e) => {
            set_last_error(&format!("failed to load paired script metadata: {e}"));
            return StatusCode::InternalError;
        }
    };

    match with_world_mut(|world| {
        let type_names = world
            .get_resource::<ScriptTypeMap>()
            .map(|stm| {
                stm.iter_script_components()
                    .map(|(_, type_id)| {
                        (
                            *type_id,
                            stm.type_name(*type_id).map(|name| name.to_owned()),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let registrations = type_names
            .iter()
            .map(|(type_id, maybe_name)| {
                maybe_name
                    .as_deref()
                    .map(|name| (name, type_id.0))
                    .ok_or_else(|| "registered script type has no canonical name".to_string())
            })
            .collect::<Result<Vec<_>, _>>();
        let registrations = match registrations {
            Ok(registrations) => registrations,
            Err(message) => {
                set_last_error(&message);
                return StatusCode::InternalError;
            }
        };
        if let Err(error) = fmr.validate_canonical_registrations(registrations) {
            set_last_error(&format!(
                "registered scripts do not match paired script metadata: {error}"
            ));
            return StatusCode::InternalError;
        }

        let mut blob_layouts = Vec::new();
        for (type_id, _) in &type_names {
            if let Some(entry) = fmr.get_by_id(type_id.0) {
                blob_layouts.push((
                    *type_id,
                    entry.blob_size as usize,
                    entry.blob_alignment as usize,
                ));
            }
        }

        world.insert_resource(fmr);

        for (type_id, blob_size, blob_alignment) in blob_layouts {
            let status = register_field_blob_layout(world, type_id, blob_size, blob_alignment);
            if status != StatusCode::Ok {
                return status;
            }
        }

        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
