//! The C ABI of the script harness: a managed test installs one harness
//! world on its thread, attaches scripts to it through
//! `acacia_script_attach`, and steps their callbacks one pass at a time.
//!
//! Every call names the harness by the handle its install returned, so a
//! test never steps a world another test installed. A pass that a script
//! callback breaks returns `InternalError` with the last error naming the
//! failure.
//!
//! Between calls the harness world stays bound as the thread's script world,
//! so the test reaches it through the engine's exports. A call unbinds it
//! while it runs, as a player's world is unbound during its frame, so the
//! pass binds it around each managed crossing the way a frame does.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use acacia_scripting_core::dispatch::ManagedScriptDispatchPacketFn;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::world_ptr::InstalledWorld;
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::harness::ScriptHarness;

thread_local! {
    static HARNESS: RefCell<Option<(u64, InstalledWorld<ScriptHarness>)>> = const { RefCell::new(None) };
}

/// Build a harness world whose managed callbacks go to `dispatch_packet`,
/// bind it as this thread's script world, and return its handle. Returns
/// zero with the last error set when `dispatch_packet` is null or a world is
/// already bound on this thread.
///
/// # Safety
///
/// A non-null `dispatch_packet` must be the managed packet dispatch entry,
/// callable on this thread until the harness is uninstalled, and must not
/// unwind.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_script_harness_install(dispatch_packet: Option<ManagedScriptDispatchPacketFn>) -> u64 {
    acacia_ffi_abi::guard(|| {
        let Some(dispatch_packet) = dispatch_packet else {
            set_last_error("the script harness needs the managed dispatch entry");
            return 0;
        };
        let installed = HARNESS.with(|slot| slot.try_borrow().map_or(true, |slot| slot.is_some()));
        if installed {
            set_last_error("a script harness is already installed on this thread");
            return 0;
        }
        let harness = Box::new(ScriptHarness::new(dispatch_packet));
        let handle = std::ptr::from_ref(&*harness) as u64;
        let Ok(harness) = InstalledWorld::install(harness, ScriptHarness::world) else {
            set_last_error("script world pointer already set");
            return 0;
        };
        HARNESS.with(|slot| *slot.borrow_mut() = Some((handle, harness)));
        handle
    })
}

/// Unbind and free the harness `handle` names. Returns `InvalidHandle`, and
/// frees nothing, for any other handle or while a pass is running.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_harness_uninstall(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let removed = HARNESS.with(|slot| {
            let mut slot = slot.try_borrow_mut().ok()?;
            let pinned = slot
                .as_mut()
                .is_some_and(|(pinned, harness)| *pinned == handle && harness.try_uninstall());
            if pinned { slot.take() } else { None }
        });
        let Some(removed) = removed else {
            set_last_error("no script harness with this handle can be uninstalled on this thread");
            return StatusCode::InvalidHandle;
        };
        // The world drops outside the slot's borrow.
        drop(removed);
        StatusCode::Ok
    })
}

/// Set the frame delta later updates of the harness advance by.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_harness_set_delta_time(handle: u64, delta_time: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_time(handle, delta_time, ScriptHarness::set_delta_time))
}

/// Set the unscaled frame delta later updates of the harness advance by.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_harness_set_unscaled_delta_time(handle: u64, unscaled_delta_time: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_time(handle, unscaled_delta_time, ScriptHarness::set_unscaled_delta_time))
}

/// Set the fixed timestep later fixed updates of the harness advance by.
/// A fixed tick needs a positive step, so zero is refused.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_harness_set_fixed_delta_time(handle: u64, fixed_delta_time: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if fixed_delta_time == 0.0 {
            set_last_error("a harness fixed timestep must be positive");
            return StatusCode::InvalidArgument;
        }
        with_time(handle, fixed_delta_time, ScriptHarness::set_fixed_delta_time)
    })
}

/// Advance the frame clock and run the enable transitions, `Start` and
/// `Update`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_harness_update(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_harness(handle, |harness| {
            harness.update();
            StatusCode::Ok
        })
    })
}

/// Advance the fixed clock and run `FixedUpdate` on started scripts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_harness_fixed_update(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_harness(handle, |harness| {
            harness.fixed_update();
            StatusCode::Ok
        })
    })
}

/// Run `LateUpdate` on started scripts.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_harness_late_update(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_harness(handle, |harness| {
            harness.late_update();
            StatusCode::Ok
        })
    })
}

/// Run the application callback whose callback mask bit is `callback_bit`
/// on started scripts. Returns `InvalidArgument` for a bit that names no
/// application callback.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_harness_application_signal(handle: u64, callback_bit: u16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_harness(handle, |harness| {
            if harness.application_signal(callback_bit) {
                StatusCode::Ok
            } else {
                set_last_error(&format!(
                    "callback bit {callback_bit:#06x} names no application callback"
                ));
                StatusCode::InvalidArgument
            }
        })
    })
}

/// Destroy `node` and its descendants, running `OnDisable` and `OnDestroy`
/// on their scripts. Returns `EntityDead` for a node that is not alive.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_harness_destroy(handle: u64, node: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_harness(handle, |harness| {
            if harness.destroy(node.into()) {
                StatusCode::Ok
            } else {
                set_last_error("the node to destroy is not alive");
                StatusCode::EntityDead
            }
        })
    })
}

fn with_time(handle: u64, seconds: f32, set: fn(&mut ScriptHarness, f32)) -> StatusCode {
    if !seconds.is_finite() || seconds < 0.0 {
        set_last_error(&format!(
            "a harness time step must be finite and not negative, got {seconds}"
        ));
        return StatusCode::InvalidArgument;
    }
    with_harness(handle, |harness| {
        set(harness, seconds);
        StatusCode::Ok
    })
}

/// Run `step` on the harness `handle` names with its world unbound, then
/// bind the world again, also when `step` panics.
fn with_harness(handle: u64, step: impl FnOnce(&mut ScriptHarness) -> StatusCode) -> StatusCode {
    HARNESS.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            set_last_error("a script harness call cannot run inside a script callback");
            return StatusCode::InternalError;
        };
        let Some((pinned, installed)) = slot.take_if(|(pinned, _)| *pinned == handle) else {
            set_last_error("no script harness with this handle is installed on this thread");
            return StatusCode::InvalidHandle;
        };
        let mut harness = match installed.into_owner() {
            Ok(harness) => harness,
            Err(installed) => {
                *slot = Some((pinned, installed));
                set_last_error("the script harness world is borrowed");
                return StatusCode::InternalError;
            }
        };
        let outcome = catch_unwind(AssertUnwindSafe(|| step(&mut harness)));
        let Ok(installed) = InstalledWorld::install(harness, ScriptHarness::world) else {
            panic!("a script harness call left another world bound on its thread");
        };
        *slot = Some((pinned, installed));
        outcome.unwrap_or_else(|payload| resume_unwind(payload))
    })
}
