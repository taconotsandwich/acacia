//! `acacia_graphics_*` option exports over `acacia-render`'s [`Graphics`].
//! A render scale or sample count of zero crosses the ABI as `None`: the
//! value the render pipeline settings choose. [`Graphics`] says what part
//! of the output each option reaches.

use acacia_ffi_abi::{ArgError, Out};
use acacia_gpu::GpuDevice;
use acacia_render::{
    CameraRenderers, Graphics, GraphicsDeviceLimits, GraphicsError, MsaaSampleCount, RenderConfigError,
    RenderTargetSettings, ScreenSize, engine,
};
use acacia_scripting_core::checked_write::{read_resource_with, write_resource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::types::FfiGraphicsDeviceLimits;
use acacia_scripting_core::{StatusCode, report};

use crate::rendering_error::{keep, rendering_call, status_of};

const GRAPHICS_OVERLAY: &str = "graphics";
const MISSING_GRAPHICS: &str = "graphics options resource is unavailable";

fn read_graphics<T>(out: Out<'_, T>, value: impl FnOnce(&Graphics) -> T) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    read_resource_with(GRAPHICS_OVERLAY, MISSING_GRAPHICS, |graphics: &Graphics| {
        out.write(value(graphics));
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// Read the render scale the cameras draw at into `out`, or 0 when the
/// render pipeline settings choose it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_get_render_scale(out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_graphics(out, |graphics| graphics.render_scale().unwrap_or(0.0)))
}

/// Draw the cameras at `render_scale` times their outputs' size, or at the
/// scale the render pipeline settings choose for 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_set_render_scale(render_scale: f32) -> StatusCode {
    rendering_call(|| {
        let render_scale = (render_scale != 0.0).then_some(render_scale);
        write_resource(
            GRAPHICS_OVERLAY,
            MISSING_GRAPHICS,
            |graphics| engine::check_set_render_scale(graphics, render_scale).inspect_err(keep),
            engine::apply_set_render_scale,
        )
    })
}

/// Read the multisample count the cameras draw with into `out`, or 0 when
/// the render pipeline settings choose it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_get_msaa_sample_count(out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_graphics(out, |graphics| {
            graphics.msaa_sample_count().map_or(0, |count| count as u32)
        })
    })
}

/// Draw the cameras with `msaa_sample_count` samples a pixel (1, 2, 4 or
/// 8), or with the count the render pipeline settings choose for 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_set_msaa_sample_count(msaa_sample_count: u32) -> StatusCode {
    rendering_call(|| {
        let msaa_sample_count = match msaa_sample_count {
            0 => None,
            1 => Some(MsaaSampleCount::One),
            2 => Some(MsaaSampleCount::Two),
            4 => Some(MsaaSampleCount::Four),
            8 => Some(MsaaSampleCount::Eight),
            _ => {
                set_last_error("msaa_sample_count must be 1, 2, 4 or 8, or 0 for the render pipeline's count");
                return StatusCode::InvalidArgument;
            }
        };
        write_resource::<Graphics, _, core::convert::Infallible>(
            GRAPHICS_OVERLAY,
            MISSING_GRAPHICS,
            |_| Ok(msaa_sample_count),
            engine::apply_set_msaa_sample_count,
        )
    })
}

fn ffi_device_limits(limits: GraphicsDeviceLimits) -> FfiGraphicsDeviceLimits {
    FfiGraphicsDeviceLimits {
        max_uniform_buffer_binding_size: limits.max_uniform_buffer_binding_size,
        max_storage_buffer_binding_size: limits.max_storage_buffer_binding_size,
        max_buffer_size: limits.max_buffer_size,
        max_texture_dimension_1d: limits.max_texture_dimension_1d,
        max_texture_dimension_2d: limits.max_texture_dimension_2d,
        max_texture_dimension_3d: limits.max_texture_dimension_3d,
        max_texture_array_layers: limits.max_texture_array_layers,
        max_bind_groups: limits.max_bind_groups,
        max_bindings_per_bind_group: limits.max_bindings_per_bind_group,
        max_sampled_textures_per_shader_stage: limits.max_sampled_textures_per_shader_stage,
        max_samplers_per_shader_stage: limits.max_samplers_per_shader_stage,
        max_storage_buffers_per_shader_stage: limits.max_storage_buffers_per_shader_stage,
        max_storage_textures_per_shader_stage: limits.max_storage_textures_per_shader_stage,
        max_uniform_buffers_per_shader_stage: limits.max_uniform_buffers_per_shader_stage,
        min_uniform_buffer_offset_alignment: limits.min_uniform_buffer_offset_alignment,
        min_storage_buffer_offset_alignment: limits.min_storage_buffer_offset_alignment,
        max_vertex_buffers: limits.max_vertex_buffers,
        max_vertex_attributes: limits.max_vertex_attributes,
        max_vertex_buffer_array_stride: limits.max_vertex_buffer_array_stride,
        max_color_attachments: limits.max_color_attachments,
        max_compute_workgroup_storage_size: limits.max_compute_workgroup_storage_size,
        max_compute_workgroup_size_x: limits.max_compute_workgroup_size_x,
        max_compute_workgroup_size_y: limits.max_compute_workgroup_size_y,
        max_compute_workgroup_size_z: limits.max_compute_workgroup_size_z,
        max_compute_invocations_per_workgroup: limits.max_compute_invocations_per_workgroup,
        max_compute_workgroups_per_dimension: limits.max_compute_workgroups_per_dimension,
        _pad: 0,
    }
}

/// Read the active multisample count the cameras actually draw with (after
/// device lowering) into `out`, or `0` when no render target settings exist.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_get_active_msaa_sample_count(out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_world(|world| {
            world
                .get_resource::<RenderTargetSettings>()
                .and_then(|settings| engine::msaa_sample_count_from_u32(settings.sample_count))
                .map_or(0, |count| count as u32)
        }) {
            Some(count) => {
                out.write(count);
                StatusCode::Ok
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Read the curated limits of the active [`GpuDevice`] into `out`, or return
/// [`StatusCode::NotReady`] when no GPU device exists in the world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_get_device_limits(out: Out<'_, FfiGraphicsDeviceLimits>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_world(|world| {
            world
                .get_resource::<GpuDevice>()
                .map(|gpu| engine::graphics_device_limits_from_rhi(gpu.limits()))
        }) {
            Some(Some(limits)) => {
                out.write(ffi_device_limits(limits));
                StatusCode::Ok
            }
            Some(None) => StatusCode::NotReady,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Read the brightness each frame a player sees is shown at into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_get_brightness(out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_graphics(out, Graphics::brightness))
}

/// Show each frame a player sees at `brightness`: 1 shows it as drawn.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_set_brightness(brightness: f32) -> StatusCode {
    rendering_call(|| {
        write_resource(
            GRAPHICS_OVERLAY,
            MISSING_GRAPHICS,
            |graphics| engine::check_set_brightness(graphics, brightness).inspect_err(keep),
            engine::apply_set_brightness,
        )
    })
}

/// Draw at the quality level at index `level`, or at the one automatic
/// selection picks for -1, from the start of the next frame.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_set_quality_level(level: i32) -> StatusCode {
    rendering_call(|| {
        let level = match level {
            -1 => None,
            level => match usize::try_from(level) {
                Ok(level) => Some(level),
                Err(_) => {
                    set_last_error("level must be a quality level index, or -1 to select it automatically");
                    return StatusCode::InvalidArgument;
                }
            },
        };
        status_of(write_world(|world| {
            let mut renderers = world
                .get_resource_mut::<CameraRenderers>()
                .ok_or(GraphicsError::RenderersNotAssembled)?;
            renderers.set_quality_level(level).map_err(|error| match error {
                RenderConfigError::UnknownQualityLevel { level, count } => {
                    GraphicsError::UnknownQualityLevel { level, count }
                }
                _ => GraphicsError::RenderersNotAssembled,
            })
        }))
    })
}

/// The index of the quality level set for the cameras, or -1 while automatic
/// selection picks it or the cameras are not assembled.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_get_quality_level() -> i32 {
    acacia_ffi_abi::guard(|| {
        read_world(|world| {
            world
                .get_resource::<CameraRenderers>()
                .and_then(|renderers| renderers.quality_level())
                .and_then(|level| i32::try_from(level).ok())
                .unwrap_or(-1)
        })
        .unwrap_or(-1)
    })
}

/// Read the active [`ScreenSize`] resource into `out_width` and `out_height`
/// (writes 0x0 when no [`ScreenSize`] resource is inserted).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_screen_size_get(out_width: Out<'_, u32>, out_height: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_width.is_null() {
            return report("out_width", ArgError::Null { len: None });
        }
        if out_height.is_null() {
            return report("out_height", ArgError::Null { len: None });
        }
        match read_world(|world| {
            world
                .get_resource::<ScreenSize>()
                .map_or(ScreenSize::default(), |size| *size)
        }) {
            Some(size) => {
                out_width.write(size.width());
                out_height.write(size.height());
                StatusCode::Ok
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg(test)]
#[path = "tests/graphics_options.rs"]
mod tests;
