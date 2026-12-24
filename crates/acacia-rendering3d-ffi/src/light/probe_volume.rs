use crate::ffi_types::FfiProbeVolume;
use crate::ffi_types::FfiProbeVolumeMode;
use acacia_ffi_abi::{ArgError, In, Out, copy_exact, query_out_slice, required};
use acacia_light3d::engine::{self, Light3DWriteError};
use acacia_light3d::{ProbeVolume, ProbeVolumeMode};
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

const KEY: &str = "acacia.render3d.ProbeVolume";
const MISSING: &str = "entity has no ProbeVolume";

fn decode(data: FfiProbeVolume) -> Result<ProbeVolume, Light3DWriteError> {
    let mode = match data.mode {
        FfiProbeVolumeMode::BAKED => ProbeVolumeMode::Baked,
        _ => return Err(Light3DWriteError::InvalidProbeVolume),
    };
    Ok(ProbeVolume::default()
        .with_mode(mode)
        .with_size(glam::Vec3::new(data.size_x, data.size_y, data.size_z))
        .with_spacing(data.spacing)
        .with_blend_distance(data.blend_distance)
        .with_priority(data.priority))
}

fn encode(volume: &ProbeVolume) -> FfiProbeVolume {
    let size = volume.size();
    FfiProbeVolume {
        mode: match volume.mode() {
            ProbeVolumeMode::Baked => FfiProbeVolumeMode::BAKED,
        },
        size_x: size.x,
        size_y: size.y,
        size_z: size.z,
        spacing: volume.spacing(),
        blend_distance: volume.blend_distance(),
        priority: volume.priority(),
    }
}

/// Read the entity's [`ProbeVolume`] into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_probe_volume_get(entity: FfiEntity, out: Out<'_, FfiProbeVolume>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_component::<ProbeVolume>(entity.into(), KEY, MISSING) {
            Ok(volume) => {
                out.write(encode(&volume));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Replace the entity's [`ProbeVolume`] with `data`. A missing volume fails
/// with `ComponentNotFound` and nothing is added.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_probe_volume_set(entity: FfiEntity, data: In<'_, FfiProbeVolume>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let value = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        let volume = match decode(value) {
            Ok(volume) => volume,
            Err(err) => {
                set_last_error(&err.to_string());
                return StatusCode::InvalidArgument;
            }
        };
        write_component(
            entity.into(),
            KEY,
            MISSING,
            |current| engine::check_replace_probe_volume(current, volume),
            engine::apply_replace_probe_volume,
        )
    })
}

/// # Safety
/// `out_ptr` is null for a size query, or points to `out_len` writable u16 slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_probe_volume_data_values(
    handle: u64,
    out_dimensions: Out<'_, [u32; 3]>,
    out_ptr: *mut u16,
    out_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_len` writable u16 slots, or null to query the count.
        let out = match unsafe { query_out_slice(out_ptr, out_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return -1;
            }
        };
        let Some(data) = acacia_scripting_core::assets::loaded_asset::<acacia_light3d::ProbeVolumeData>(handle) else {
            set_last_error("handle is not loaded probes data");
            return -1;
        };
        let channels = data.rgba16_float();
        if !out.is_empty() && out.len() < channels.len() {
            set_last_error("lighting data output is too small");
            return -1;
        }
        out_dimensions.write(data.counts());
        copy_exact(out, channels).required as i32
    })
}

#[cfg(test)]
#[path = "../tests/light/probe_volume.rs"]
mod tests;
