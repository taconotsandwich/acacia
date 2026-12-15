use acacia_input::InputResource;
use acacia_input::layout::LayoutFile;
use acacia_scripting_core::abi::utf8;
use acacia_scripting_core::ffi::access::write_resource;
use acacia_scripting_core::{StatusCode, report};

/// # Safety
/// `data` points to `length` readable bytes, or `length` is 0. The bytes are
/// UTF-8 JSON holding an array of layout schemas.
///
/// A negative `length`, or a null `data` with a nonzero `length`, is refused
/// with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_provider_layouts(data: *const u8, length: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `data` as `length` readable UTF-8 bytes.
        let text = match unsafe { utf8(data, length) } {
            Ok(text) => text,
            Err(err) => return report("data", err),
        };
        let Ok(files) = serde_json::from_str::<Vec<LayoutFile>>(text) else {
            return StatusCode::InvalidArgument;
        };
        write_resource::<InputResource, _>(|input| {
            let mut additions: Vec<LayoutFile> = Vec::new();
            for file in files {
                if let Some(existing) = input.layouts().get(&file.name) {
                    if existing.base().map(|base| base.name()) != file.extends.as_deref()
                        || existing
                            .controls()
                            .into_iter()
                            .filter(|control| control.layout == file.name)
                            .map(|control| control.control)
                            .ne(file.controls.iter())
                    {
                        return StatusCode::InvalidArgument;
                    }
                } else if let Some(existing) = additions.iter().find(|other| other.name == file.name) {
                    if existing != &file {
                        return StatusCode::InvalidArgument;
                    }
                } else {
                    additions.push(file);
                }
            }
            input
                .add_layouts(additions)
                .map_or(StatusCode::InvalidArgument, |()| StatusCode::Ok)
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
