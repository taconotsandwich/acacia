use std::ffi::{CStr, c_char, c_int, c_long, c_uint, c_void};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const LAV_CURRENT: c_uint = 2;
const LA_FLG_BINDTO: c_uint = 0x01;
const LA_FLG_BINDFROM: c_uint = 0x02;
const JACK_FAILURE: c_uint = 1;
const JACK_SERVER_ERROR: c_uint = 32;

#[repr(C)]
pub struct Elf64Sym {
    pub st_name: u32,
    pub st_info: u8,
    pub st_other: u8,
    pub st_shndx: u16,
    pub st_value: u64,
    pub st_size: u64,
}

static REAL_OPEN: AtomicUsize = AtomicUsize::new(0);
static REAL_CLOSE: AtomicUsize = AtomicUsize::new(0);
static REAL_ACTIVATE: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_CLIENT: AtomicUsize = AtomicUsize::new(0);
static INJECTED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn reject_second_stream(name: *const c_char, options: c_uint, status: *mut c_uint) -> *mut c_void {
    if ACTIVE_CLIENT.load(Ordering::SeqCst) != 0 && !INJECTED.swap(true, Ordering::SeqCst) {
        if !status.is_null() {
            // SAFETY: caller supplied a writable `jack_status_t` output pointer.
            unsafe { *status = JACK_FAILURE | JACK_SERVER_ERROR };
        }
        return std::ptr::null_mut();
    }
    let address = REAL_OPEN.load(Ordering::Acquire);
    if address == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: `REAL_OPEN` stores the resolved address of `jack_client_open`.
    let real: unsafe extern "C" fn(*const c_char, c_uint, *mut c_uint, ...) -> *mut c_void =
        unsafe { std::mem::transmute(address) };
    // SAFETY: forwards the caller's arguments directly to `jack_client_open`.
    unsafe { real(name, options, status) }
}

unsafe extern "C" fn close_client(client: *mut c_void) -> c_int {
    let address = REAL_CLOSE.load(Ordering::Acquire);
    if address == 0 {
        return -1;
    }
    // SAFETY: `REAL_CLOSE` stores the resolved address of `jack_client_close`.
    let real: unsafe extern "C" fn(*mut c_void) -> c_int = unsafe { std::mem::transmute(address) };
    // SAFETY: forwards the caller's client pointer directly to `jack_client_close`.
    let result = unsafe { real(client) };
    let _ = ACTIVE_CLIENT.compare_exchange(client as usize, 0, Ordering::SeqCst, Ordering::SeqCst);
    result
}

unsafe extern "C" fn activate_client(client: *mut c_void) -> c_int {
    let address = REAL_ACTIVATE.load(Ordering::Acquire);
    if address == 0 {
        return -1;
    }
    // SAFETY: `REAL_ACTIVATE` stores the resolved address of `jack_activate`.
    let real: unsafe extern "C" fn(*mut c_void) -> c_int = unsafe { std::mem::transmute(address) };
    // SAFETY: forwards the caller's client pointer directly to `jack_activate`.
    let result = unsafe { real(client) };
    if result == 0 {
        let _ = ACTIVE_CLIENT.compare_exchange(0, client as usize, Ordering::SeqCst, Ordering::SeqCst);
    }
    result
}

#[unsafe(no_mangle)]
pub extern "C" fn la_version(version: c_uint) -> c_uint {
    version.min(LAV_CURRENT)
}

#[unsafe(no_mangle)]
pub extern "C" fn la_objopen(_map: *mut c_void, _namespace: c_long, _cookie: *mut usize) -> c_uint {
    LA_FLG_BINDTO | LA_FLG_BINDFROM
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn la_symbind64(
    symbol: *mut Elf64Sym,
    _index: c_uint,
    _reference: *mut usize,
    _definition: *mut usize,
    _flags: *mut c_uint,
    name: *const c_char,
) -> usize {
    if symbol.is_null() {
        return 0;
    }
    // SAFETY: `ld.so` passes a readable `Elf64Sym` pointer when non-null.
    let value = unsafe { (*symbol).st_value } as usize;
    if name.is_null() {
        return value;
    }
    // SAFETY: `ld.so` passes a NUL-terminated symbol name when non-null.
    match unsafe { CStr::from_ptr(name) }.to_bytes() {
        b"jack_client_open" => {
            REAL_OPEN.store(value, Ordering::Release);
            reject_second_stream as *const () as usize
        }
        b"jack_client_close" => {
            REAL_CLOSE.store(value, Ordering::Release);
            close_client as *const () as usize
        }
        b"jack_activate" => {
            REAL_ACTIVATE.store(value, Ordering::Release);
            activate_client as *const () as usize
        }
        _ => value,
    }
}
