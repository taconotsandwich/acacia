#[cfg(feature = "shader-authoring")]
#[path = "shader_layout.rs"]
mod compiled;
#[cfg(feature = "shader-authoring")]
pub use compiled::*;

pub fn put_floats(bytes: &mut [u8], offset: usize, values: &[f32]) {
    for (slot, value) in bytes[offset..].chunks_exact_mut(4).zip(values) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
}
