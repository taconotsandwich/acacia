#[path = "compute/buffers.rs"]
mod buffers;
#[path = "compute/errors.rs"]
mod errors;
#[path = "compute/parameters.rs"]
mod parameters;
#[path = "compute/shader.rs"]
mod shader;
#[cfg(feature = "test-fixtures")]
mod test_fixtures;
pub use buffers::{
    acacia_compute_buffer_create, acacia_compute_buffer_destroy, acacia_compute_buffer_get_count,
    acacia_compute_buffer_get_data, acacia_compute_buffer_get_stride, acacia_compute_buffer_set_data,
    acacia_readback_get_data, acacia_readback_poll, acacia_readback_release, acacia_readback_request_buffer,
    acacia_readback_request_texture,
};
pub use errors::{acacia_compute_buffer_last_error, acacia_compute_shader_last_error};
pub use parameters::{
    acacia_compute_shader_set_buffer, acacia_compute_shader_set_float, acacia_compute_shader_set_int,
    acacia_compute_shader_set_storage_texture, acacia_compute_shader_set_texture, acacia_compute_shader_set_vector,
};
pub use shader::{
    acacia_compute_shader_destroy, acacia_compute_shader_dispatch, acacia_compute_shader_dispatch_indirect,
    acacia_compute_shader_input, acacia_compute_shader_instantiate, acacia_compute_shader_kernel,
};
#[cfg(feature = "test-fixtures")]
pub use test_fixtures::{acacia_test_compute_render_texture_create, acacia_test_compute_shader_install};

pub fn register() {
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-compute-ffi",
    exports: [
        acacia_compute_buffer_create,
        acacia_compute_buffer_destroy,
        acacia_compute_buffer_get_count,
        acacia_compute_buffer_get_data,
        acacia_compute_buffer_get_stride,
        acacia_compute_buffer_last_error,
        acacia_compute_buffer_set_data,
        acacia_readback_get_data,
        acacia_readback_poll,
        acacia_readback_release,
        acacia_readback_request_buffer,
        acacia_readback_request_texture,
        acacia_compute_shader_set_buffer,
        acacia_compute_shader_set_float,
        acacia_compute_shader_set_int,
        acacia_compute_shader_set_storage_texture,
        acacia_compute_shader_set_texture,
        acacia_compute_shader_set_vector,
        acacia_compute_shader_destroy,
        acacia_compute_shader_dispatch,
        acacia_compute_shader_dispatch_indirect,
        acacia_compute_shader_input,
        acacia_compute_shader_instantiate,
        acacia_compute_shader_kernel,
        acacia_compute_shader_last_error,
        #[cfg(feature = "test-fixtures")]
        acacia_test_compute_shader_install,
        #[cfg(feature = "test-fixtures")]
        acacia_test_compute_render_texture_create,
    ],
}

#[cfg(test)]
#[path = "tests/compute/mod.rs"]
mod tests;
