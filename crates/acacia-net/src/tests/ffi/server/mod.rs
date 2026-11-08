use std::mem::MaybeUninit;

use super::*;

fn slice(bytes: &[u8]) -> FfiByteSlice {
    FfiByteSlice {
        ptr: bytes.as_ptr(),
        len: bytes.len() as i32,
    }
}

#[test]
fn malformed_configuration_is_rejected_before_world_access_or_callback_retention() {
    let mut options = FfiServerListener {
        transport: 2,
        address: slice(b"127.0.0.1:7777"),
        path: slice(b"/game"),
        origins: std::ptr::null(),
        origin_count: 65,
        security: 0,
        certificates: std::ptr::null(),
        certificate_count: 0,
        private_key: slice(b""),
    };
    let check = |options: &FfiServerListener| {
        let mut lease = MaybeUninit::new(u64::MAX);
        // SAFETY: all records and byte slices are live; invalid null/count
        // combinations are explicitly tested before any dereference.
        let result = unsafe { acacia_net_server_start(options, 1, 0, None, 0, Some(&mut lease)) };
        assert_eq!(
            result,
            acacia_scripting_core::StatusCode::InvalidArgument as u32
        );
        // SAFETY: `lease` starts initialized and the export only overwrites it.
        assert_eq!(unsafe { lease.assume_init() }, 0);
    };
    check(&options);
    options.origin_count = 1;
    check(&options);
    options.origin_count = 0;
    options.security = 3;
    check(&options);
    options.security = 0;
    options.path.len = i32::MAX;
    check(&options);
    options.path = slice(b"/game");
    options.private_key = slice(b"unused key");
    check(&options);
}
