use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
use windows_sys::Win32::Security::Authorization::{GetSecurityInfo, SE_FILE_OBJECT};
use windows_sys::Win32::Security::{
    ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
    GetSecurityDescriptorControl, PSECURITY_DESCRIPTOR, SE_DACL_PROTECTED,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_ALL_ACCESS, READ_CONTROL};
use windows_sys::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE;

use super::super::windows::CurrentUser;
use super::*;

/// One entry of a file's DACL.
#[derive(Debug, PartialEq, Eq)]
struct Entry {
    allows: bool,
    mask: u32,
    current_user: bool,
}

/// Whether the DACL of `path` is protected from inheritance, and its entries.
fn dacl(path: &Path) -> (bool, Vec<Entry>) {
    let file = OpenOptions::new()
        .access_mode(READ_CONTROL)
        .open(path)
        .unwrap();
    let user = CurrentUser::query().unwrap();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `file` is open with READ_CONTROL access, and `dacl` and
    // `descriptor` are live, writable pointers on this frame; the owner, group
    // and SACL are not asked for.
    let status = unsafe {
        GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    assert_eq!(
        status,
        ERROR_SUCCESS,
        "{}",
        io::Error::from_raw_os_error(status as i32)
    );
    assert!(!dacl.is_null(), "a null DACL grants everyone everything");
    let mut control = 0;
    let mut revision = 0;
    // SAFETY: `descriptor` is the security descriptor GetSecurityInfo just
    // returned, and `control` and `revision` are live, writable locals.
    let read = unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) };
    assert_ne!(read, 0, "{}", io::Error::last_os_error());
    // SAFETY: `dacl` points into `descriptor`, which stays allocated until the
    // LocalFree below.
    let count = unsafe { (*dacl).AceCount };
    let entries = (0..u32::from(count))
        .map(|index| {
            let mut ace: *mut std::ffi::c_void = std::ptr::null_mut();
            // SAFETY: `dacl` is valid and `index` is below its ACE count.
            let found = unsafe { GetAce(dacl, index, &mut ace) };
            assert_ne!(found, 0, "{}", io::Error::last_os_error());
            let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
            // SAFETY: GetAce returned a pointer to ACE `index` inside `dacl`.
            // Every ACE starts with its header; an access-allowed ACE also
            // holds its mask and then its SID at `SidStart`.
            unsafe {
                let allows = u32::from((*ace).Header.AceType) == ACCESS_ALLOWED_ACE_TYPE;
                let sid = (&raw mut (*ace).SidStart).cast();
                Entry {
                    allows,
                    mask: if allows { (*ace).Mask } else { 0 },
                    current_user: allows && EqualSid(sid, user.sid()) != 0,
                }
            }
        })
        .collect();
    // SAFETY: GetSecurityInfo allocated `descriptor` with LocalAlloc, and
    // nothing reads it, or `dacl` inside it, after this.
    unsafe { LocalFree(descriptor) };
    (control & SE_DACL_PROTECTED != 0, entries)
}

#[test]
fn on_windows_the_current_user_alone_is_granted_and_nothing_is_inherited() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("token.json");

    create_private_file(&path)
        .unwrap()
        .write_all(b"secret")
        .unwrap();

    let (protected, entries) = dacl(&path);
    assert!(protected, "the DACL still inherits from the directory");
    assert_eq!(
        entries,
        [Entry {
            allows: true,
            mask: FILE_ALL_ACCESS,
            current_user: true,
        }]
    );
}
