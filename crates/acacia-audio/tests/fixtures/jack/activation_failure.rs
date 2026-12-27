use std::ffi::{CStr, c_char, c_int, c_long, c_uint, c_void};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

const LAV_CURRENT: c_uint = 2;
const LA_FLG_BINDTO: c_uint = 0x01;
const LA_FLG_BINDFROM: c_uint = 0x02;

#[repr(C)]
pub struct Elf64Sym {
    pub st_name: u32,
    pub st_info: u8,
    pub st_other: u8,
    pub st_shndx: u16,
    pub st_value: u64,
    pub st_size: u64,
}

static REAL_ACTIVATE: AtomicUsize = AtomicUsize::new(0);
static ATTEMPTS: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn reject_first_two(client: *mut c_void) -> c_int {
    if ATTEMPTS.fetch_add(1, Ordering::SeqCst) < 2 {
        return -1;
    }
    let address = REAL_ACTIVATE.load(Ordering::Acquire);
    if address == 0 {
        return -1;
    }
    // SAFETY: `REAL_ACTIVATE` stores the resolved address of `jack_activate`.
    let real: unsafe extern "C" fn(*mut c_void) -> c_int = unsafe { std::mem::transmute(address) };
    // SAFETY: forwards the caller's client pointer directly to `jack_activate`.
    unsafe { real(client) }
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
    if unsafe { CStr::from_ptr(name) }.to_bytes() == b"jack_activate" {
        REAL_ACTIVATE.store(value, Ordering::Release);
        return reject_first_two as *const () as usize;
    }
    value
}
