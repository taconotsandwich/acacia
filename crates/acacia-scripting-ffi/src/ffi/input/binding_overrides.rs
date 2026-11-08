use super::bindings::{intern, status};
use super::helpers::decode_str;
use acacia_input::InputResource;
use acacia_input::rebind::BindingOverrides;
use acacia_scripting_core::abi::{Out, required};
use acacia_scripting_core::ffi::access::write_resource;
use acacia_scripting_core::{
    FfiInputBindingOverrideIssue, FfiInputOverrideSummary, StatusCode, report,
};

/// # Safety
/// `out_issues` holds `capacity` writable entries or is null.
unsafe fn copy(
    input: &mut InputResource,
    snapshot: BindingOverrides,
    out_summary: Out<'_, FfiInputOverrideSummary>,
    out_issues: *mut FfiInputBindingOverrideIssue,
    capacity: i32,
) -> StatusCode {
    let out_summary = match required(out_summary) {
        Ok(out) => out,
        Err(err) => return report("out_summary", err),
    };
    if capacity < 0 {
        return StatusCode::InvalidArgument;
    }
    let count = snapshot.issues().len();
    out_summary.write(FfiInputOverrideSummary {
        toml: intern(input, &snapshot.to_toml()),
        count: snapshot.len() as i32,
        issues: count as i32,
    });
    if count <= capacity as usize && !out_issues.is_null() {
        for (index, issue) in snapshot.issues().iter().enumerate() {
            unsafe {
                out_issues.add(index).write(FfiInputBindingOverrideIssue {
                    key: intern(input, &issue.key),
                    reason: intern(input, &issue.reason),
                });
            }
        }
    }
    StatusCode::Ok
}

/// # Safety
/// `out_issues` holds `capacity` writable entries or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_overrides_save(
    user_index: i32,
    out_summary: Out<'_, FfiInputOverrideSummary>,
    out_issues: *mut FfiInputBindingOverrideIssue,
    capacity: i32,
) -> StatusCode {
    super::user_access::write_user(user_index, |input, user| {
        match input.save_binding_overrides(user) {
            Ok(saved) => unsafe { copy(input, saved, out_summary, out_issues, capacity) },
            Err(error) => status(Err(error)),
        }
    })
    .unwrap_or_else(|status| status)
}

/// # Safety
/// `text_ptr` holds `text_len` UTF-8 bytes, and `out_issues` holds `capacity` entries or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_overrides_parse(
    text_ptr: *const u8,
    text_len: i32,
    out_summary: Out<'_, FfiInputOverrideSummary>,
    out_issues: *mut FfiInputBindingOverrideIssue,
    capacity: i32,
) -> StatusCode {
    let Some(text) = (unsafe {
        if text_len == 0 {
            Some("")
        } else {
            decode_str(text_ptr, text_len)
        }
    }) else {
        return StatusCode::InvalidArgument;
    };
    write_resource::<InputResource, _>(|input| {
        let parsed = input.parse_binding_overrides(text);
        unsafe { copy(input, parsed, out_summary, out_issues, capacity) }
    })
    .unwrap_or(StatusCode::InternalError)
}

/// # Safety
/// Text points to `text_len` UTF-8 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_overrides_load(
    user_index: i32,
    text_ptr: *const u8,
    text_len: i32,
) -> StatusCode {
    let Some(text) = (unsafe {
        if text_len == 0 {
            Some("")
        } else {
            decode_str(text_ptr, text_len)
        }
    }) else {
        return StatusCode::InvalidArgument;
    };
    super::user_access::write_user(user_index, |input, user| {
        let parsed = input.parse_binding_overrides(text);
        status(input.load_binding_overrides(user, &parsed).map(|_| ()))
    })
    .unwrap_or_else(|status| status)
}
