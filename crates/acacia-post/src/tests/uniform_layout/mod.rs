#[cfg(feature = "shader-authoring")]
#[path = "shader_layout.rs"]
mod compiled;
#[cfg(feature = "shader-authoring")]
pub use compiled::{Layout, check, compile_msl, registered_struct};

#[cfg(feature = "post3d")]
pub fn put_floats(bytes: &mut [u8], offset: usize, values: &[f32]) {
    for (slot, value) in bytes[offset..].as_chunks_mut::<4>().0.iter_mut().zip(values) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
}
