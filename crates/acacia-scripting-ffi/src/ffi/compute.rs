mod buffers;
mod parameters;
mod shader;
pub use buffers::{
    acacia_compute_buffer_create, acacia_compute_buffer_destroy, acacia_compute_buffer_get_count,
    acacia_compute_buffer_get_data, acacia_compute_buffer_get_stride,
    acacia_compute_buffer_set_data, acacia_readback_get_data, acacia_readback_poll,
    acacia_readback_release, acacia_readback_request_buffer,
};
pub use parameters::{
    acacia_compute_shader_set_buffer, acacia_compute_shader_set_float,
    acacia_compute_shader_set_int, acacia_compute_shader_set_texture,
    acacia_compute_shader_set_vector,
};
pub use shader::{
    acacia_compute_shader_destroy, acacia_compute_shader_dispatch,
    acacia_compute_shader_find_kernel, acacia_compute_shader_instantiate,
};

#[cfg(test)]
#[path = "../tests/ffi/compute/mod.rs"]
mod tests;
