use acacia_core::TextureRef;
use acacia_ecs::{MutRef, World};
use acacia_ffi_abi::In;
use acacia_gpu::ComputeInput;
use acacia_gpu::compute_buffer::{ComputeBufferEntry, ComputeBufferRegistry};
use acacia_gpu::compute_shader::{ComputeInputError, ComputeShaderHandle, ComputeShaderRegistry};
use acacia_gpu::engine::{RuntimeRenderTextureState, compute_input_from_parts};
use acacia_gpu::runtime_render_texture::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry};
use acacia_rhi::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::conversions::texture_ref;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::types::FfiTextureRef;

use super::errors::{ShaderCallError, in_world, shader_call};
use super::shader::shader_handle;

fn shaders_mut(world: &mut World) -> Result<MutRef<'_, ComputeShaderRegistry>, ShaderCallError> {
    world
        .get_resource_mut::<ComputeShaderRegistry>()
        .ok_or(ShaderCallError::MissingResource("ComputeShaderRegistry"))
}

/// Set an input of shader `handle` with `set`, which gets the registry, the
/// shader and the input in `slot` of the shader `owner`.
fn set_input(
    handle: u64,
    owner: u64,
    slot: u32,
    set: impl FnOnce(&mut ComputeShaderRegistry, ComputeShaderHandle, ComputeInput) -> Result<(), ComputeInputError>,
) -> StatusCode {
    shader_call(|| {
        in_world(with_world_mut(|world| {
            let mut shaders = shaders_mut(world)?;
            set(
                &mut shaders,
                shader_handle(handle),
                compute_input_from_parts(owner, slot),
            )?;
            Ok(StatusCode::Ok)
        }))
    })
}

/// Set a scalar float input.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_set_float(
    handle: u64,
    input_shader: u64,
    input_slot: u32,
    value: f32,
) -> StatusCode {
    set_input(handle, input_shader, input_slot, |shaders, shader, input| {
        shaders.set_float(shader, input, value)
    })
}

/// Set a scalar int input.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_set_int(
    handle: u64,
    input_shader: u64,
    input_slot: u32,
    value: i32,
) -> StatusCode {
    set_input(handle, input_shader, input_slot, |shaders, shader, input| {
        shaders.set_int(shader, input, value)
    })
}

/// Set a vec4 input.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_set_vector(
    handle: u64,
    input_shader: u64,
    input_slot: u32,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
) -> StatusCode {
    set_input(handle, input_shader, input_slot, |shaders, shader, input| {
        shaders.set_vector(shader, input, [x, y, z, w])
    })
}

/// Bind a compute buffer to a storage buffer input.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_set_buffer(
    handle: u64,
    input_shader: u64,
    input_slot: u32,
    buffer_handle: u64,
) -> StatusCode {
    shader_call(|| {
        in_world(with_world_mut(|world| {
            let buffer = Handle::<ComputeBufferEntry>::from_bits(buffer_handle).filter(|&buffer| {
                world
                    .get_resource::<ComputeBufferRegistry>()
                    .is_some_and(|buffers| buffers.get(buffer).is_some())
            });
            let input = compute_input_from_parts(input_shader, input_slot);
            shaders_mut(world)?.set_buffer_binding(shader_handle(handle), input, buffer)?;
            Ok(StatusCode::Ok)
        }))
    })
}

/// Bind a texture reference to a sampled texture input.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_set_texture(
    handle: u64,
    input_shader: u64,
    input_slot: u32,
    texture: In<'_, FfiTextureRef>,
) -> StatusCode {
    shader_call(|| {
        let texture: TextureRef = match texture_ref("texture", texture) {
            Ok(texture) => texture,
            Err(status) => return Ok(status),
        };
        in_world(with_world_mut(|world| {
            let input = compute_input_from_parts(input_shader, input_slot);
            shaders_mut(world)?.set_texture_binding(shader_handle(handle), input, texture)?;
            Ok(StatusCode::Ok)
        }))
    })
}

/// Bind an owned render texture to a write-only storage texture input.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_compute_shader_set_storage_texture(
    handle: u64,
    input_shader: u64,
    input_slot: u32,
    runtime_render_texture: u64,
) -> StatusCode {
    shader_call(|| {
        in_world(with_world_mut(|world| {
            let render_texture = {
                let render_textures = world
                    .get_resource::<RuntimeRenderTextureRegistry>()
                    .ok_or(ShaderCallError::MissingResource("RuntimeRenderTextureRegistry"))?;
                Handle::<RuntimeRenderTextureEntry>::from_bits(runtime_render_texture).and_then(|handle| {
                    let entry = render_textures.get(handle)?;
                    Some((handle, entry.format, RuntimeRenderTextureState::of(entry).sample_count))
                })
            };
            let input = compute_input_from_parts(input_shader, input_slot);
            shaders_mut(world)?.set_storage_texture_binding(shader_handle(handle), input, render_texture)?;
            Ok(StatusCode::Ok)
        }))
    })
}
