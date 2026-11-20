#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut core::ffi::c_void;
    fn GetProcAddress(module: *mut core::ffi::c_void, name: *const u8) -> *mut core::ffi::c_void;
}

#[crate::native_export]
#[unsafe(no_mangle)]
extern "C" fn acacia_ffi_abi_export_probe(value: u32) -> u32 {
    value + 1
}

#[test]
fn an_unreferenced_c_entry_point_is_callable_through_the_process_export_table() {
    // SAFETY: null requests this executable, and the export name is a static
    // NUL-terminated string. The entry point has the signature declared above.
    unsafe {
        let module = GetModuleHandleW(core::ptr::null());
        let address = GetProcAddress(module, c"acacia_ffi_abi_export_probe".as_ptr().cast());
        assert!(
            !address.is_null(),
            "the C entry point is absent from the PE export table"
        );
        let function: extern "C" fn(u32) -> u32 = core::mem::transmute(address);
        assert_eq!(function(41), 42);
    }
}
