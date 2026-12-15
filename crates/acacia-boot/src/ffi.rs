use core::fmt::{self, Write};
use core::time::Duration;

use crate::{Host, TickStatus};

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

/// Boots the host from a content image and an optional 16-byte seed.
///
/// A null `content_ptr`, a zero `content_len` or a `content_len` above
/// `isize::MAX` returns `ACACIA_HOST_ERR_NULL`; a null `seed_ptr` boots with
/// the all-zero seed.
///
/// # Safety
///
/// This is the `acacia_host.h` contract. A non-null `content_ptr` must name
/// `content_len` readable bytes, and a non-null `seed_ptr` must name 16
/// readable bytes. Both ranges must stay valid and unmodified for the whole
/// call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_host_init(content_ptr: *const u8, content_len: usize, seed_ptr: *const u8) -> i32 {
    acacia_ffi_abi::guard(|| {
        let mut host = HOST.lock();
        if host.is_some() {
            return ACACIA_HOST_ERR_ALREADY_INIT;
        }

        // SAFETY: acacia_host.h: a non-null content_ptr names content_len readable
        // bytes that stay unmodified for this call.
        let content = match unsafe { acacia_ffi_abi::slice(content_ptr, content_len) } {
            Ok(content) if !content.is_empty() => content,
            _ => return ACACIA_HOST_ERR_NULL,
        };
        let mut seed = [0; 16];
        if !seed_ptr.is_null() {
            // SAFETY: acacia_host.h: a non-null seed_ptr names 16 readable bytes
            // that stay unmodified for this call.
            match unsafe { acacia_ffi_abi::slice(seed_ptr, seed.len()) } {
                Ok(bytes) => seed.copy_from_slice(bytes),
                Err(_) => return ACACIA_HOST_ERR_NULL,
            }
        }

        match Host::boot(content, seed) {
            Ok(booted) => {
                *host = Some(booted);
                ACACIA_HOST_OK
            }
            Err(error) => {
                report_error(&error);
                ACACIA_HOST_ERR_BOOT
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_host_tick(delta_ns: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_host_shutdown() -> i32 {
    acacia_ffi_abi::guard(|| {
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_host_exit_code() -> i32 {
    acacia_ffi_abi::guard(|| {
        let host = HOST.lock();
        let Some(host) = host.as_ref() else {
            return ACACIA_HOST_ERR_NOT_INIT;
        };
        host.exit_code().unwrap_or(0)
    })
}

pub fn report_panic(info: &core::panic::PanicInfo<'_>) -> ! {
    let message = format_panic_message(info);
    hooks::on_panic(message.as_bytes());
    loop {
        core::hint::spin_loop();
    }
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
    host.app().world.resource::<AppExit>().request_with_code(code);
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
