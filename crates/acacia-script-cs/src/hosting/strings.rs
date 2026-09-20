use std::ffi::OsStr;
use std::path::Path;

#[cfg(windows)]
pub type HostChar = u16;
#[cfg(not(windows))]
pub type HostChar = std::ffi::c_char;

pub(super) struct HostString {
    #[cfg(windows)]
    value: Vec<u16>,
    #[cfg(not(windows))]
    value: std::ffi::CString,
}

impl HostString {
    pub(super) fn from_path(path: &Path) -> Self {
        Self::from_os_str(path.as_os_str())
    }

    pub(super) fn new(value: &str) -> Self {
        Self::from_os_str(OsStr::new(value))
    }

    fn from_os_str(value: &OsStr) -> Self {
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let mut value: Vec<u16> = value.encode_wide().collect();
            assert!(
                !value.contains(&0),
                "hosting strings must not contain nulls"
            );
            value.push(0);
            Self { value }
        }
        #[cfg(not(windows))]
        {
            use std::os::unix::ffi::OsStrExt;
            Self {
                value: std::ffi::CString::new(value.as_bytes())
                    .expect("hosting strings must not contain nulls"),
            }
        }
    }

    pub(super) fn as_ptr(&self) -> *const HostChar {
        self.value.as_ptr()
    }
}

#[cfg(test)]
#[path = "../tests/hosting/strings/mod.rs"]
mod tests;
