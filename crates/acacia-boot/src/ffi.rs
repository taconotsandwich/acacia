use core::fmt::{self, Write};
use core::panic::PanicInfo;
use core::slice;
use core::time::Duration;

use crate::{Host, ScriptManifest, TickStatus};

mod hooks;

pub const ACACIA_HOST_OK: i32 = 0;
pub const ACACIA_HOST_ERR_ALREADY_INIT: i32 = -1;
pub const ACACIA_HOST_ERR_NOT_INIT: i32 = -2;
pub const ACACIA_HOST_ERR_NULL: i32 = -3;
pub const ACACIA_HOST_ERR_BOOT: i32 = -4;
pub const ACACIA_HOST_ERR_TICK: i32 = -5;
pub const ACACIA_HOST_ERR_SHUTDOWN: i32 = -6;

const ACACIA_HOST_EXIT_REQUESTED: i32 = 1;
const MESSAGE_CAPACITY: usize = 256;

static HOST: spin::Mutex<Option<Host>> = spin::Mutex::new(None);

#[cfg(not(test))]
extern "C" {
    fn acacia_host_scripts_manifest() -> *const ScriptManifest;
}

#[cfg(test)]
static TEST_MANIFEST: ScriptManifest = ScriptManifest::EMPTY;

#[cfg(test)]
#[no_mangle]
pub extern "C" fn acacia_host_scripts_manifest() -> *const ScriptManifest {
    &TEST_MANIFEST
}

#[cfg(not(test))]
fn manifest_ptr() -> *const ScriptManifest {
    // SAFETY: firmware provides a callable manifest getter for the process lifetime.
    unsafe { acacia_host_scripts_manifest() }
}

#[cfg(test)]
fn manifest_ptr() -> *const ScriptManifest {
    acacia_host_scripts_manifest()
}

struct MessageBuffer {
    bytes: [u8; MESSAGE_CAPACITY],
    len: usize,
}

impl MessageBuffer {
    const fn new() -> Self {
        Self {
            bytes: [0; MESSAGE_CAPACITY],
            len: 0,
        }
    }

    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Write for MessageBuffer {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let count = value.len().min(MESSAGE_CAPACITY - self.len);
        self.bytes[self.len..self.len + count].copy_from_slice(&value.as_bytes()[..count]);
        self.len += count;
        Ok(())
    }
}

fn format_panic_message(message: &impl fmt::Display) -> MessageBuffer {
    let mut buffer = MessageBuffer::new();
    let _ = write!(&mut buffer, "{message}");
    buffer
}

fn report_error(error: &impl fmt::Display) {
    let message = format_panic_message(error);
    hooks::log(3, message.as_bytes());
}

fn manifest() -> &'static ScriptManifest {
    let manifest = manifest_ptr();
    if manifest.is_null() {
        &ScriptManifest::EMPTY
    } else {
        // SAFETY: a non-null getter result points to an immutable static manifest.
        unsafe { &*manifest }
    }
}

#[no_mangle]
pub extern "C" fn acacia_host_init(
    content_ptr: *const u8,
    content_len: usize,
    seed_ptr: *const u8,
) -> i32 {
    let mut host = HOST.lock();
    if host.is_some() {
        return ACACIA_HOST_ERR_ALREADY_INIT;
    }
    if content_ptr.is_null() || content_len == 0 {
        return ACACIA_HOST_ERR_NULL;
    }

    // SAFETY: firmware promises content_len readable bytes at a non-null content_ptr.
    let content = unsafe { slice::from_raw_parts(content_ptr, content_len) };
    let mut seed = [0; 16];
    if !seed_ptr.is_null() {
        // SAFETY: a non-null seed_ptr names exactly 16 readable bytes.
        unsafe { seed.copy_from_slice(slice::from_raw_parts(seed_ptr, 16)) };
    }

    match Host::boot(content, manifest(), seed) {
        Ok(booted) => {
            *host = Some(booted);
            ACACIA_HOST_OK
        }
        Err(error) => {
            report_error(&error);
            ACACIA_HOST_ERR_BOOT
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_host_tick(delta_ns: u64) -> i32 {
    let mut host = HOST.lock();
    let Some(host) = host.as_mut() else {
        return ACACIA_HOST_ERR_NOT_INIT;
    };
    match host.tick(Duration::from_nanos(delta_ns)) {
        Ok(TickStatus::Running) => ACACIA_HOST_OK,
        Ok(TickStatus::Exit(_)) => ACACIA_HOST_EXIT_REQUESTED,
        Err(error) => {
            report_error(&error);
            ACACIA_HOST_ERR_TICK
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_host_shutdown() -> i32 {
    let Some(host) = HOST.lock().take() else {
        return ACACIA_HOST_ERR_NOT_INIT;
    };
    match host.shutdown() {
        Ok(()) => ACACIA_HOST_OK,
        Err(error) => {
            report_error(&error);
            ACACIA_HOST_ERR_SHUTDOWN
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_host_exit_code() -> i32 {
    let host = HOST.lock();
    let Some(host) = host.as_ref() else {
        return ACACIA_HOST_ERR_NOT_INIT;
    };
    host.exit_code().unwrap_or(0)
}

pub fn report_panic(info: &PanicInfo<'_>) -> ! {
    let message = format_panic_message(info);
    hooks::on_panic(message.as_bytes());
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(all(feature = "bare", not(feature = "std")))]
#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    report_panic(info)
}

#[cfg(all(feature = "bare", not(feature = "std")))]
#[no_mangle]
pub extern "C" fn rust_eh_personality() {
    // The bare linkcheck decides whether this stays; panic=abort and prebuilt alloc may reference it.
}

#[cfg(test)]
pub(crate) fn __reset_for_tests() {
    *HOST.lock() = None;
    hooks::__reset_for_tests();
}

#[cfg(test)]
pub(crate) fn __request_exit_for_tests(code: i32) {
    use acacia_app::AppExit;

    let host = HOST.lock();
    let host = host.as_ref().expect("test host should be initialized");
    host.app()
        .world
        .resource::<AppExit>()
        .request_with_code(code);
}

#[cfg(test)]
pub(crate) fn __format_panic_message_for_tests(message: &impl fmt::Display) -> alloc::vec::Vec<u8> {
    format_panic_message(message).as_bytes().to_vec()
}

#[cfg(test)]
pub(crate) fn __record_panic_for_tests(message: &[u8]) -> alloc::vec::Vec<alloc::string::String> {
    hooks::on_panic(message);
    hooks::__panic_messages_for_tests()
}
