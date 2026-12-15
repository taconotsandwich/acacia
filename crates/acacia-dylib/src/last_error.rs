use alloc::{ffi::CString, string::String};
#[cfg(feature = "std")]
use core::cell::RefCell;
use core::ffi::c_char;
use core::sync::atomic::{AtomicPtr, Ordering};

#[cfg(feature = "std")]
std::thread_local! {
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

#[cfg(not(feature = "std"))]
static LAST_ERROR: spin::Mutex<Option<CString>> = spin::Mutex::new(None);

/// The host's `set_error`, once an engine has loaded the plugin holding this copy
/// of the crate.
static HOST_SET_ERROR: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

/// Send this copy's messages to the host from now on, which is the copy C# reads.
pub(crate) fn connect_host(set_error: unsafe extern "C" fn(*const c_char)) {
    HOST_SET_ERROR.store(set_error as *mut (), Ordering::Release);
}

/// Store a per-thread error message that a C# caller can read after a failed
/// plugin call. Interior NUL bytes are stripped (CString cannot hold them).
/// With `std` disabled, the message is process-global rather than per-thread.
pub fn set_last_error(msg: impl Into<String>) {
    let mut message: String = msg.into();
    message.retain(|c| c != '\0');
    let message = CString::new(message).unwrap_or_default();
    let host = HOST_SET_ERROR.load(Ordering::Acquire);
    if host.is_null() {
        store_last_error(message);
    } else {
        // SAFETY: only `connect_host` stores here, from a function of this type,
        // and the engine outlives every plugin it loads.
        let set_error = unsafe { core::mem::transmute::<*mut (), unsafe extern "C" fn(*const c_char)>(host) };
        // SAFETY: `set_error` is the host's own function, and `message` is a
        // NUL-terminated string it copies before returning.
        unsafe { set_error(message.as_ptr()) };
    }
}

#[cfg(feature = "std")]
pub(crate) fn store_last_error(message: CString) {
    LAST_ERROR.with(|cell| *cell.borrow_mut() = Some(message));
}

#[cfg(not(feature = "std"))]
pub(crate) fn store_last_error(message: CString) {
    *LAST_ERROR.lock() = Some(message);
}

/// Return a pointer to the NUL-terminated UTF-8 error string for the current
/// thread, or a pointer to an empty string if none has been set. With `std`, it
/// is valid until the next `set_last_error` call on the same thread. With `std`
/// disabled, the message is process-global and valid until any caller next
/// invokes `set_last_error`.
pub fn get_last_error() -> *const u8 {
    get_last_error_impl()
}

/// The engine's export of [`get_last_error`], read by C#'s `PluginError`.
#[cfg(any(feature = "loader", feature = "host-symbol"))]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_plugin_last_error() -> *const u8 {
    acacia_ffi_abi::guard(get_last_error)
}

#[cfg(feature = "std")]
fn get_last_error_impl() -> *const u8 {
    LAST_ERROR.with(|cell| {
        let b = cell.borrow();
        match b.as_ref() {
            Some(c) => c.as_ptr().cast(),
            None => c"".as_ptr().cast(),
        }
    })
}

#[cfg(not(feature = "std"))]
fn get_last_error_impl() -> *const u8 {
    let guard = LAST_ERROR.lock();
    match guard.as_ref() {
        Some(c) => c.as_ptr().cast(),
        None => c"".as_ptr().cast(),
    }
}

// The tests read the returned pointer after other code may run; only the
// thread-local `std` slot keeps it alive across parallel tests.
#[cfg(all(test, feature = "std"))]
#[path = "tests/last_error/mod.rs"]
mod tests;
