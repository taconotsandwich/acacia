//! Standard per-user directories resolved directly from the operating system.

#[cfg(any(test, unix))]
use std::ffi::OsString;
#[cfg(any(test, all(unix, not(any(target_os = "macos", target_os = "ios")))))]
use std::path::Path;
use std::path::PathBuf;

/// Resolved standard user directories for one platform environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PlatformDirs {
    pub(crate) home: Option<PathBuf>,
    pub(crate) data: Option<PathBuf>,
    pub(crate) data_local: Option<PathBuf>,
    pub(crate) config_local: Option<PathBuf>,
    pub(crate) state: Option<PathBuf>,
    pub(crate) cache: Option<PathBuf>,
}

impl PlatformDirs {
    pub(crate) fn current() -> Self {
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        {
            Self::from_xdg(
                unix_home_dir(),
                std::env::var_os("XDG_DATA_HOME"),
                std::env::var_os("XDG_CONFIG_HOME"),
                std::env::var_os("XDG_STATE_HOME"),
                std::env::var_os("XDG_CACHE_HOME"),
            )
        }
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            Self::from_apple_home(unix_home_dir())
        }
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Shell::{FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_RoamingAppData};
            Self::from_windows_known_folders(
                known_folder(&FOLDERID_Profile),
                known_folder(&FOLDERID_RoamingAppData),
                known_folder(&FOLDERID_LocalAppData),
            )
        }
        #[cfg(not(any(unix, windows)))]
        {
            Self::default()
        }
    }

    #[cfg(any(test, all(unix, not(any(target_os = "macos", target_os = "ios")))))]
    pub(crate) fn from_xdg(
        home: Option<PathBuf>,
        xdg_data_home: Option<OsString>,
        xdg_config_home: Option<OsString>,
        xdg_state_home: Option<OsString>,
        xdg_cache_home: Option<OsString>,
    ) -> Self {
        let data = xdg_dir(xdg_data_home, home.as_deref(), ".local/share");
        let config_local = xdg_dir(xdg_config_home, home.as_deref(), ".config");
        let state = xdg_dir(xdg_state_home, home.as_deref(), ".local/state");
        let cache = xdg_dir(xdg_cache_home, home.as_deref(), ".cache");
        Self {
            home,
            data_local: data.clone(),
            data,
            config_local,
            state,
            cache,
        }
    }

    #[cfg(any(test, target_os = "macos", target_os = "ios"))]
    pub(crate) fn from_apple_home(home: Option<PathBuf>) -> Self {
        let app_support = home
            .as_deref()
            .map(|dir| dir.join("Library").join("Application Support"));
        let cache = home.as_deref().map(|dir| dir.join("Library").join("Caches"));
        Self {
            home,
            data: app_support.clone(),
            data_local: app_support.clone(),
            config_local: app_support,
            state: None,
            cache,
        }
    }

    #[cfg(any(test, windows))]
    pub(crate) fn from_windows_known_folders(
        profile: Option<PathBuf>,
        roaming_app_data: Option<PathBuf>,
        local_app_data: Option<PathBuf>,
    ) -> Self {
        Self {
            home: profile,
            data: roaming_app_data,
            data_local: local_app_data.clone(),
            config_local: local_app_data.clone(),
            state: None,
            cache: local_app_data,
        }
    }
}

/// The current user's home directory: `$HOME` (or the password database entry
/// when `$HOME` is unset or empty) on Unix, `{FOLDERID_Profile}` on Windows,
/// and `None` on targets without user home directories.
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        unix_home_dir()
    }
    #[cfg(windows)]
    {
        known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_Profile)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

/// The current user's roaming data directory: `$XDG_DATA_HOME` or
/// `$HOME/.local/share` on Linux and other non-Apple Unix targets,
/// `$HOME/Library/Application Support` on Apple targets,
/// `{FOLDERID_RoamingAppData}` on Windows, and `None` elsewhere.
pub fn data_dir() -> Option<PathBuf> {
    #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
    {
        absolute_env_path(std::env::var_os("XDG_DATA_HOME"))
            .or_else(|| unix_home_dir().map(|dir| dir.join(".local/share")))
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    {
        unix_home_dir().map(|dir| dir.join("Library").join("Application Support"))
    }
    #[cfg(windows)]
    {
        known_folder(&windows_sys::Win32::UI::Shell::FOLDERID_RoamingAppData)
    }
    #[cfg(not(any(unix, windows)))]
    {
        None
    }
}

#[cfg(any(test, unix))]
pub(crate) fn non_empty_path(value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|raw| !raw.is_empty()).map(PathBuf::from)
}

#[cfg(any(test, all(unix, not(any(target_os = "macos", target_os = "ios")))))]
fn absolute_env_path(value: Option<OsString>) -> Option<PathBuf> {
    value.map(PathBuf::from).filter(|path| path.is_absolute())
}

#[cfg(any(test, all(unix, not(any(target_os = "macos", target_os = "ios")))))]
fn xdg_dir(env_value: Option<OsString>, home: Option<&Path>, fallback_relative: &str) -> Option<PathBuf> {
    absolute_env_path(env_value).or_else(|| home.map(|dir| dir.join(fallback_relative)))
}

#[cfg(unix)]
fn unix_home_dir() -> Option<PathBuf> {
    non_empty_path(std::env::var_os("HOME")).or_else(fallback_unix_home_dir)
}

#[cfg(all(unix, target_os = "android"))]
fn fallback_unix_home_dir() -> Option<PathBuf> {
    None
}

#[cfg(all(unix, not(target_os = "android")))]
fn fallback_unix_home_dir() -> Option<PathBuf> {
    use std::ffi::{CStr, OsStr};
    use std::mem::MaybeUninit;
    use std::os::unix::ffi::OsStrExt;

    const INITIAL_BUFFER_BYTES: usize = 1024;
    const MAX_BUFFER_BYTES: usize = 1 << 20;

    // SAFETY: `getuid` and `sysconf` have no preconditions and are thread-safe.
    let (uid, configured) = unsafe { (libc::getuid(), libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX)) };
    let mut capacity = usize::try_from(configured)
        .ok()
        .filter(|&size| size > 0)
        .unwrap_or(INITIAL_BUFFER_BYTES)
        .min(MAX_BUFFER_BYTES);

    loop {
        let mut pwd = MaybeUninit::<libc::passwd>::uninit();
        let mut buffer = vec![0 as libc::c_char; capacity];
        let mut result: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: `pwd` points to writable `libc::passwd` storage, `buffer` is
        // writable for `capacity` bytes, and `result` is a writable pointer on
        // this frame; none escape before `pw_dir` is copied into a `PathBuf`.
        let status = unsafe { libc::getpwuid_r(uid, pwd.as_mut_ptr(), buffer.as_mut_ptr(), buffer.len(), &mut result) };
        if status == 0 {
            if result.is_null() {
                return None;
            }
            // SAFETY: When `getpwuid_r` returns 0 with a non-null `result`,
            // `result` points to the initialized `pwd` and `pw_dir` is either
            // null or a NUL-terminated C string backed by `buffer`.
            let dir_ptr = unsafe { (*result).pw_dir };
            if dir_ptr.is_null() {
                return None;
            }
            // SAFETY: `dir_ptr` was checked non-null and points to a
            // NUL-terminated string inside `buffer`, which outlives `bytes`.
            let bytes = unsafe { CStr::from_ptr(dir_ptr) }.to_bytes();
            if bytes.is_empty() {
                return None;
            }
            return Some(PathBuf::from(OsStr::from_bytes(bytes)));
        }
        if status != libc::ERANGE || capacity >= MAX_BUFFER_BYTES {
            return None;
        }
        capacity = capacity.saturating_mul(2).min(MAX_BUFFER_BYTES);
    }
}

#[cfg(windows)]
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::S_OK;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    use windows_sys::core::PWSTR;

    let mut raw: PWSTR = std::ptr::null_mut();
    // SAFETY: `id` references a static `KNOWNFOLDERID`, `0` requests default
    // resolution, a null token selects the current user, and `raw` is a
    // writable pointer on this frame. Per `SHGetKnownFolderPath`'s contract,
    // `raw` must be passed to `CoTaskMemFree` whether the call succeeds or
    // fails (`CoTaskMemFree` is a no-op on null).
    let status = unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut raw) };
    let resolved = if status == S_OK && !raw.is_null() {
        let mut len = 0usize;
        // SAFETY: On `S_OK` with non-null `raw`, `SHGetKnownFolderPath`
        // returns a NUL-terminated UTF-16 string allocated via `CoTaskMemAlloc`.
        while unsafe { *raw.add(len) } != 0 {
            len += 1;
        }
        // SAFETY: `raw` is valid for `len` UTF-16 units before the NUL
        // terminator and is not mutated while borrowed.
        let units = unsafe { std::slice::from_raw_parts(raw, len) };
        (!units.is_empty()).then(|| PathBuf::from(std::ffi::OsString::from_wide(units)))
    } else {
        None
    };
    // SAFETY: `raw` is either null or the `CoTaskMemAlloc` buffer returned by
    // `SHGetKnownFolderPath`, and is never read after this point.
    unsafe { CoTaskMemFree(raw.cast()) };
    resolved
}

#[cfg(test)]
#[path = "tests/user_dirs.rs"]
mod tests;
