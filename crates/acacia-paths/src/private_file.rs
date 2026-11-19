//! Files that hold a secret, such as a session token, which only the user who
//! wrote them may read.
//!
//! On Unix the file is created mode 0600. On Windows it gets a protected DACL
//! with one entry, the current user's, so it inherits nothing from its
//! directory; it is opened with no sharing until that DACL is in place, so no
//! other process can hold a handle opened under the inherited one.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// Create `path`, which must not exist yet, for writing, readable and writable
/// by the current user alone. On Windows nobody else can open the file until
/// the returned handle is closed.
pub fn create_private_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0).access_mode(windows::ACCESS);
    }
    let file = options.open(path)?;
    #[cfg(windows)]
    if let Err(error) = windows::grant_current_user_alone(&file) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(error);
    }
    Ok(file)
}

#[cfg(windows)]
mod windows {
    use std::fs::File;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, GENERIC_WRITE, HANDLE};
    use windows_sys::Win32::Security::Authorization::{SE_FILE_OBJECT, SetSecurityInfo};
    use windows_sys::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACL, ACL_REVISION, AddAccessAllowedAce, DACL_SECURITY_INFORMATION,
        GetLengthSid, GetTokenInformation, InitializeAcl, PROTECTED_DACL_SECURITY_INFORMATION,
        PSID, TOKEN_QUERY, TOKEN_USER, TokenUser,
    };
    use windows_sys::Win32::Storage::FileSystem::{FILE_ALL_ACCESS, WRITE_DAC};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    /// What the file is opened with: writing, and replacing its DACL.
    pub(super) const ACCESS: u32 = GENERIC_WRITE | WRITE_DAC;

    /// The user this process runs as, from its access token.
    pub(super) struct CurrentUser {
        /// A `TOKEN_USER`, whose SID points into this same buffer. `u64`
        /// keeps it aligned for the pointer it starts with.
        token_user: Vec<u64>,
    }

    impl CurrentUser {
        pub(super) fn query() -> io::Result<Self> {
            let mut raw: HANDLE = std::ptr::null_mut();
            // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no
            // closing, and `raw` is a live, writable HANDLE on this frame.
            if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw) } == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: OpenProcessToken succeeded, so `raw` is an open token
            // handle that nothing else owns; OwnedHandle closes it once.
            let token = unsafe { OwnedHandle::from_raw_handle(raw) };
            let mut length = 0;
            // SAFETY: `token` is open with TOKEN_QUERY access; a null buffer
            // of length 0 only asks for the length, written to `length`.
            unsafe {
                GetTokenInformation(
                    token.as_raw_handle(),
                    TokenUser,
                    std::ptr::null_mut(),
                    0,
                    &mut length,
                )
            };
            let mut token_user = vec![0_u64; (length as usize).div_ceil(size_of::<u64>())];
            // SAFETY: `token` is open with TOKEN_QUERY access, and
            // `token_user` is writable for at least `length` bytes and
            // aligned for TOKEN_USER.
            let read = unsafe {
                GetTokenInformation(
                    token.as_raw_handle(),
                    TokenUser,
                    token_user.as_mut_ptr().cast(),
                    length,
                    &mut length,
                )
            };
            if read == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self { token_user })
        }

        /// The user's SID, valid for as long as `self` lives.
        pub(super) fn sid(&self) -> PSID {
            // SAFETY: GetTokenInformation filled `token_user` with a
            // TOKEN_USER, which starts the aligned buffer.
            unsafe { (*self.token_user.as_ptr().cast::<TOKEN_USER>()).User.Sid }
        }
    }

    /// Replace the DACL of `file`, opened with WRITE_DAC, with one that grants
    /// the current user every access and inherits nothing.
    pub(super) fn grant_current_user_alone(file: &File) -> io::Result<()> {
        let user = CurrentUser::query()?;
        // SAFETY: `user.sid()` is the valid SID inside `user`, which lives
        // until the end of this function.
        let sid_length = unsafe { GetLengthSid(user.sid()) } as usize;
        // One ACE, whose SID takes the place of its `SidStart` field, in a
        // buffer of whole DWORDs as an ACL has to be.
        let words = (size_of::<ACL>() + size_of::<ACCESS_ALLOWED_ACE>() - size_of::<u32>()
            + sid_length)
            .div_ceil(size_of::<u32>());
        let mut buffer = vec![0_u32; words];
        let acl = buffer.as_mut_ptr().cast::<ACL>();
        let acl_length = (words * size_of::<u32>()) as u32;
        // SAFETY: `acl` points at `acl_length` writable, DWORD-aligned bytes.
        if unsafe { InitializeAcl(acl, acl_length, ACL_REVISION) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `acl` was initialized above with room for exactly this ACE,
        // and `user.sid()` is a valid SID.
        if unsafe { AddAccessAllowedAce(acl, ACL_REVISION, FILE_ALL_ACCESS, user.sid()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `file` is an open handle with WRITE_DAC access, `acl` is the
        // valid ACL built above and outlives the call, and the null owner,
        // group and SACL leave those untouched.
        let status = unsafe {
            SetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                acl,
                std::ptr::null(),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "tests/private_file/mod.rs"]
mod tests;
