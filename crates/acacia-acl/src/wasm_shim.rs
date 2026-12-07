use std::{
    alloc::{Layout, alloc, dealloc},
    ffi::c_void,
};

#[unsafe(no_mangle)]
extern "C" fn acacia_acl_wasm_alloc(size: usize, align: usize) -> *mut c_void {
    if size == 0 {
        return std::ptr::null_mut();
    }
    let align = align.max(16);
    let Ok(layout) = Layout::from_size_align(size, align) else {
        return std::ptr::null_mut();
    };
    // SAFETY: `layout.size()` is non-zero and `layout.align()` is a valid power of two.
    unsafe { alloc(layout).cast() }
}

#[unsafe(no_mangle)]
extern "C" fn acacia_acl_wasm_free(ptr: *mut c_void, size: usize, align: usize) {
    if ptr.is_null() || size == 0 {
        return;
    }
    let align = align.max(16);
    let Ok(layout) = Layout::from_size_align(size, align) else {
        return;
    };
    // SAFETY: `ptr` was allocated by `acacia_acl_wasm_alloc` with the matching `size` and `align`.
    unsafe { dealloc(ptr.cast(), layout) };
}
