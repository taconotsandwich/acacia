use super::common::{FfiMeshFilter, write_mesh_filter};
use acacia_render3d::MeshFilter;
use acacia_scripting_core::abi::{In, Out, required};
use acacia_scripting_core::ffi::access::{read_overlaid_or_component, write_overlaid_or_enqueue};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_filter_get(entity: FfiEntity, out: Out<'_, FfiMeshFilter>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read_overlaid_or_component::<MeshFilter, _, [u8; 16]>(
            entity,
            "acacia.mesh_filter",
            "entity has no MeshFilter",
            out,
            |mesh| FfiMeshFilter { mesh },
            |filter| FfiMeshFilter::from(filter.clone()),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_filter_set(entity: FfiEntity, data: In<'_, FfiMeshFilter>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let ffi_filter = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };

        write_overlaid_or_enqueue(
            entity,
            "acacia.mesh_filter",
            ffi_filter.mesh,
            move |e| {
                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::Render3dCommand::SetMeshFilter {
                        entity: e,
                        data: ffi_filter,
                    },
                );
            },
            move |world, e| {
                write_mesh_filter(world, e, &ffi_filter);
                StatusCode::Ok
            },
        )
    })
}
