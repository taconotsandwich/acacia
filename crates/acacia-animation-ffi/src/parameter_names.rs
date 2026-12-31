//! The export that interns an animation parameter name for the 2D and 3D
//! animator parameter exports.

use acacia_animation_core::AnimationParameterName;
use acacia_ffi_abi::{ArgError, Out, utf8};
use acacia_scripting_core::{StatusCode, report};

/// Intern an animation parameter name, writing the number the parameter
/// setters and getters take. The number holds for the life of the process.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animation_intern_parameter_name(
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        out.write(AnimationParameterName::new(name).raw());
        StatusCode::Ok
    })
}
