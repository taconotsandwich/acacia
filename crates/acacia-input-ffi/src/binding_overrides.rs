#[cfg(feature = "input-maps")]
use super::bindings::status;
#[cfg(feature = "input-maps")]
use super::names::intern;
#[cfg(feature = "input-maps")]
use crate::ffi_types::FfiInputBindingOverrideIssue;
#[cfg(feature = "input-maps")]
use crate::ffi_types::FfiInputOverrideSummary;
#[cfg(not(feature = "input-maps"))]
use crate::ffi_types::{FfiInputBindingOverrideIssue, FfiInputOverrideSummary};
#[cfg(not(feature = "input-maps"))]
use acacia_ffi_abi::Out;
#[cfg(feature = "input-maps")]
use acacia_ffi_abi::{ArgError, Out, query_out_slice, utf8};
#[cfg(feature = "input-maps")]
use acacia_input::engine::InputState;
#[cfg(feature = "input-maps")]
use acacia_input::rebind::InputBindingOverrides;
#[cfg(not(feature = "input-maps"))]
use acacia_scripting_core::StatusCode;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::{StatusCode, report};
#[cfg(feature = "input-maps")]
use std::mem::MaybeUninit;

/// Issue slots as read from C#: the checked buffer, or the argument error to
/// report after the summary check.
#[cfg(feature = "input-maps")]
type IssueSlots<'a> = Result<&'a mut [MaybeUninit<FfiInputBindingOverrideIssue>], ArgError>;

#[cfg(feature = "input-maps")]
fn copy(
    input: &mut InputState,
    snapshot: InputBindingOverrides,
    out_summary: Out<'_, FfiInputOverrideSummary>,
    out_issues: IssueSlots<'_>,
) -> StatusCode {
    if out_summary.is_null() {
        return report("out_summary", ArgError::Null { len: None });
    }
    let out_issues = match out_issues {
        Ok(out) => out,
        Err(err) => return report("out_issues", err),
    };
    let count = snapshot.issues().len();
    out_summary.write(FfiInputOverrideSummary {
        toml: intern(input, &snapshot.to_toml()),
        count: snapshot.len() as i32,
        issues: count as i32,
    });
    if let Some(slots) = out_issues.get_mut(..count) {
        for (slot, issue) in slots.iter_mut().zip(snapshot.issues()) {
            slot.write(FfiInputBindingOverrideIssue {
                key: intern(input, &issue.key),
                reason: intern(input, &issue.reason),
            });
        }
    }
    StatusCode::Ok
}

/// # Safety
/// `out_issues` is null or points to `capacity` writable entries.
///
/// A negative `capacity`, or a misaligned `out_issues` with a nonzero
/// `capacity`, is refused with the last error set; a null `out_issues` is a
/// size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_overrides_save(
    user_index: i32,
    out_summary: Out<'_, FfiInputOverrideSummary>,
    out_issues: *mut FfiInputBindingOverrideIssue,
    capacity: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!(
            (user_index, out_summary, out_issues, capacity),
            StatusCode::Unsupported,
            {
                // SAFETY: C# passes `out_issues` as `capacity` writable entries, or null to skip the issues.
                let out_issues = unsafe { query_out_slice(out_issues, capacity) };
                super::user_access::write_user(
                    user_index,
                    acacia_input::BindingError::InvalidUser(acacia_input::InputUserError::InvalidUser),
                    |input, user| match input.save_binding_overrides(user) {
                        Ok(saved) => copy(input, saved, out_summary, out_issues),
                        Err(error) => status(Err(error)),
                    },
                )
                .unwrap_or_else(|status| status)
            }
        )
    })
}

/// # Safety
/// `text_ptr` points to `text_len` readable bytes, and `out_issues` is null or
/// points to `capacity` writable entries.
///
/// A negative `text_len` or `capacity`, a null `text_ptr` with a nonzero
/// `text_len`, or a misaligned `out_issues` with a nonzero `capacity`, is
/// refused with the last error set; a null `out_issues` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_overrides_parse(
    text_ptr: *const u8,
    text_len: i32,
    out_summary: Out<'_, FfiInputOverrideSummary>,
    out_issues: *mut FfiInputBindingOverrideIssue,
    capacity: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!(
            (text_ptr, text_len, out_summary, out_issues, capacity),
            StatusCode::Unsupported,
            {
                // SAFETY: C# passes `text_ptr` as `text_len` readable UTF-8 bytes.
                let text = match unsafe { utf8(text_ptr, text_len) } {
                    Ok(text) => text,
                    Err(err) => return report("text_ptr", err),
                };
                // SAFETY: C# passes `out_issues` as `capacity` writable entries, or null to skip the issues.
                let out_issues = unsafe { query_out_slice(out_issues, capacity) };
                crate::write_input(|input| {
                    let parsed = input.parse_binding_overrides(text);
                    copy(input, parsed, out_summary, out_issues)
                })
                .unwrap_or(StatusCode::InternalError)
            }
        )
    })
}

/// # Safety
/// `text_ptr` points to `text_len` readable bytes, or `text_len` is 0.
///
/// A negative `text_len`, or a null `text_ptr` with a nonzero `text_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_binding_overrides_load(
    user_index: i32,
    text_ptr: *const u8,
    text_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, text_ptr, text_len), StatusCode::Unsupported, {
            // SAFETY: C# passes `text_ptr` as `text_len` readable UTF-8 bytes.
            let text = match unsafe { utf8(text_ptr, text_len) } {
                Ok(text) => text,
                Err(err) => return report("text_ptr", err),
            };
            super::user_access::write_user(
                user_index,
                acacia_input::BindingError::InvalidUser(acacia_input::InputUserError::InvalidUser),
                |input, user| {
                    let parsed = input.parse_binding_overrides(text);
                    status(input.load_binding_overrides(user, &parsed).map(|_| ()))
                },
            )
            .unwrap_or_else(|status| status)
        })
    })
}
