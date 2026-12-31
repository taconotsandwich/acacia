use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

use acacia_app::{AppExit, FrameDemand, PlayerSettings};
use acacia_ffi_abi::{ArgError, Out, copy_exact, query_out_slice, utf8};
#[cfg(any(target_os = "macos", test))]
use acacia_paths::bundle::outer_macos_contents_dir_from_helper_executable;
use acacia_paths::{AcaciaPathError, AcaciaPaths};
use acacia_scripting_core::checked_write::{read_resource_with, write_resource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access;
use acacia_scripting_core::{StatusCode, report};

const EDITOR_PLAY_NATIVE_PAYLOAD_DIRECTORY: &str = "play-native-payload";
const PLAYER_SETTINGS_OVERLAY: &str = "player_settings";
const MISSING_PLAYER_SETTINGS: &str = "player settings resource is unavailable";
const INVALID_OPEN_URL_MESSAGE: &str = "URL must be absolute.";
const UNSUPPORTED_OPEN_URL_MESSAGE: &str = "Opening external URLs is not supported by this runtime.";

/// Failure returned by [`open_url`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeOpenUrlError {
    /// The URL is empty, malformed, relative, or lacks a valid scheme.
    InvalidUrl,
    /// This target platform (browser, Android, iOS) has no external URL opener.
    UnsupportedPlatform,
    /// The platform shell failed to launch the URL opener.
    SpawnProcess(String),
}

/// Where the running process staged its native payload, for as long as a play
/// session is live.
///
/// This is process state rather than a world resource on purpose: managed
/// scripts reach the getters below through the scripting world pointer, so a
/// resource would make the answer depend on which world happened to be bound at
/// the instant C# asked, and a miss would silently fall through to the packaged
/// layout.
static EDITOR_PLAY_NATIVE_PAYLOAD_PATHS: RwLock<Option<ApplicationNativePayloadPaths>> = RwLock::new(None);

#[derive(Clone, Debug, Eq, PartialEq)]
struct ApplicationNativePayloadPaths {
    library_directory: PathBuf,
    resource_directory: PathBuf,
}

impl ApplicationNativePayloadPaths {
    fn editor_play(user_paths: &AcaciaPaths, project_root: &Path) -> Self {
        let payload_directory = editor_play_native_payload_dir(user_paths, project_root);
        Self {
            library_directory: payload_directory.clone(),
            resource_directory: payload_directory,
        }
    }
}

/// The directory an editor-play session stages a project's declared native
/// libraries and resources into.
///
/// Whoever writes that payload and the managed `Application.NativeLibraryDirectory`
/// that reads it have to name the same directory, so both go through here
/// rather than each rebuilding the path from its own parts.
pub fn editor_play_native_payload_dir(user_paths: &AcaciaPaths, project_root: &Path) -> PathBuf {
    user_paths
        .project_state_dir(project_root)
        .join("editor")
        .join(EDITOR_PLAY_NATIVE_PAYLOAD_DIRECTORY)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PackagedDesktopLayout {
    #[cfg(any(target_os = "macos", test))]
    MacOs,
    #[cfg(any(not(target_os = "macos"), test))]
    Flat,
}

/// Holds the editor-play native payload paths in process state.
///
/// Dropping it puts the process back to answering from the packaged-player
/// layout, so the installation lasts exactly as long as the play session that
/// staged the payload.
#[must_use = "the payload paths stay installed only while this guard is alive"]
pub struct EditorPlayNativePayloadGuard(());

impl Drop for EditorPlayNativePayloadGuard {
    fn drop(&mut self) {
        store_native_payload_paths(None);
    }
}

/// Install the native payload paths for managed scripts running in editor play.
pub fn install_editor_play_native_payload_paths(
    project_root: &Path,
    user_paths: Option<&AcaciaPaths>,
) -> Result<EditorPlayNativePayloadGuard, AcaciaPathError> {
    let discovered_paths;
    let user_paths = match user_paths {
        Some(paths) => paths,
        None => {
            discovered_paths = AcaciaPaths::discover()?;
            &discovered_paths
        }
    };
    store_native_payload_paths(Some(ApplicationNativePayloadPaths::editor_play(
        user_paths,
        project_root,
    )));
    Ok(EditorPlayNativePayloadGuard(()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_quit(exit_code: i32) -> StatusCode {
    acacia_ffi_abi::guard(
        || match access::read_resource::<AppExit, _>(|exit| exit.request_with_code(exit_code)) {
            Ok(()) => StatusCode::Ok,
            Err(status) => {
                set_last_error("application exit resource is unavailable");
                status
            }
        },
    )
}

/// Whether the bound native world has requested application exit.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_is_exited() -> bool {
    acacia_ffi_abi::guard(|| access::read_resource::<AppExit, _>(|exit| exit.exit_code().is_some()).unwrap_or(false))
}

const FFI_ERROR_ENUM: u8 = u8::MAX;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_get_frame_update_mode() -> u8 {
    acacia_ffi_abi::guard(|| {
        access::read_resource::<FrameDemand, _>(|demand| demand.update_mode() as u8).unwrap_or_else(|_| {
            set_last_error("application frame demand resource is unavailable");
            FFI_ERROR_ENUM
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_set_frame_update_mode(mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(mode) = acacia_app::engine::frame_update_mode_from_u8(mode) else {
            set_last_error("frame update mode must be 0 or 1");
            return StatusCode::InvalidArgument;
        };
        frame_demand_status(|demand| demand.set_update_mode(mode))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_get_frame_render_mode() -> u8 {
    acacia_ffi_abi::guard(|| {
        access::read_resource::<FrameDemand, _>(|demand| demand.render_mode() as u8).unwrap_or_else(|_| {
            set_last_error("application frame demand resource is unavailable");
            FFI_ERROR_ENUM
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_set_frame_render_mode(mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(mode) = acacia_app::engine::frame_render_mode_from_u8(mode) else {
            set_last_error("frame render mode must be 0 or 1");
            return StatusCode::InvalidArgument;
        };
        frame_demand_status(|demand| demand.set_render_mode(mode))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_request_update() -> StatusCode {
    acacia_ffi_abi::guard(|| frame_demand_status(FrameDemand::request_update))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_request_render() -> StatusCode {
    acacia_ffi_abi::guard(|| frame_demand_status(FrameDemand::request_render))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_request_frame() -> StatusCode {
    acacia_ffi_abi::guard(|| frame_demand_status(FrameDemand::request_frame))
}

/// Read the most frames the player starts each second into `out`; zero or
/// below is no cap.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_get_target_frame_rate(out: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_resource_with(
            PLAYER_SETTINGS_OVERLAY,
            MISSING_PLAYER_SETTINGS,
            |settings: &PlayerSettings| {
                out.write(settings.target_frame_rate);
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Cap the frames the player starts each second at `rate`; zero or below
/// removes the cap.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_application_set_target_frame_rate(rate: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_resource::<PlayerSettings, i32, core::convert::Infallible>(
            PLAYER_SETTINGS_OVERLAY,
            MISSING_PLAYER_SETTINGS,
            |_| Ok(rate),
            |settings, rate| settings.target_frame_rate = rate,
        )
    })
}

fn frame_demand_status(request: impl FnOnce(&FrameDemand)) -> StatusCode {
    match access::read_resource::<FrameDemand, _>(request) {
        Ok(()) => StatusCode::Ok,
        Err(status) => {
            set_last_error("application frame demand resource is unavailable");
            status
        }
    }
}

/// Return the native-library directory as UTF-8.
///
/// A null or undersized buffer returns the negated required byte length. An
/// empty result returns zero. The caller owns the output buffer.
///
/// # Safety
///
/// `out_buf` must be null or point to at least `out_capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_application_native_library_directory(out_buf: *mut u8, out_capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_buf, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                Default::default()
            }
        };
        let paths = active_native_payload_paths();
        write_path(paths.as_ref().map(|paths| paths.library_directory.as_path()), out)
    })
}

/// Return the native-resource directory as UTF-8.
///
/// A null or undersized buffer returns the negated required byte length. An
/// empty result returns zero. The caller owns the output buffer.
///
/// # Safety
///
/// `out_buf` must be null or point to at least `out_capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_application_native_resource_directory(out_buf: *mut u8, out_capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_buf, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                Default::default()
            }
        };
        let paths = active_native_payload_paths();
        write_path(paths.as_ref().map(|paths| paths.resource_directory.as_path()), out)
    })
}

/// Return the active native-library payload directory for Rust scripts.
pub fn native_library_directory_path() -> Option<PathBuf> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    active_native_payload_paths().map(|paths| paths.library_directory)
}

/// Return the active native-resource payload directory for Rust scripts.
pub fn native_resource_directory_path() -> Option<PathBuf> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    active_native_payload_paths().map(|paths| paths.resource_directory)
}

/// Open an absolute external URL of any scheme using the platform shell.
///
/// Browser (`wasm32`), Android, and iOS return
/// [`NativeOpenUrlError::UnsupportedPlatform`]. Desktop platforms delegate to
/// `opener::open` (without `reveal`).
pub fn open_url(url: &str) -> Result<(), NativeOpenUrlError> {
    if !is_absolute_url(url) {
        return Err(NativeOpenUrlError::InvalidUrl);
    }
    launch_url_with_platform(url)
}

/// Open an external URL using the platform shell.
///
/// # Safety
///
/// `url_ptr` must point to `url_len` readable UTF-8 bytes, or `url_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_application_open_url(url_ptr: *const u8, url_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `url_ptr` as `url_len` readable UTF-8 bytes.
        let url = match unsafe { utf8(url_ptr, url_len) } {
            Ok(url) => url,
            Err(err) => return report("url_ptr", err),
        };
        match open_url(url) {
            Ok(()) => StatusCode::Ok,
            Err(NativeOpenUrlError::InvalidUrl) => {
                set_last_error(INVALID_OPEN_URL_MESSAGE);
                StatusCode::InvalidArgument
            }
            Err(NativeOpenUrlError::UnsupportedPlatform) => {
                set_last_error(UNSUPPORTED_OPEN_URL_MESSAGE);
                StatusCode::Unsupported
            }
            Err(NativeOpenUrlError::SpawnProcess(message)) => {
                set_last_error(&message);
                StatusCode::InternalError
            }
        }
    })
}

/// Whether `url` is a valid absolute URI of any RFC 3986 scheme.
fn is_absolute_url(url: &str) -> bool {
    if url.is_empty() || url.bytes().any(|b| b < 0x20 || b == 0x7F) {
        return false;
    }
    let Some((scheme, rest)) = url.split_once(':') else {
        return false;
    };
    let mut scheme_bytes = scheme.bytes();
    let Some(first) = scheme_bytes.next() else {
        return false;
    };
    if !first.is_ascii_alphabetic()
        || !scheme_bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return false;
    }
    if rest.is_empty() {
        return false;
    }
    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        let Some(after_slashes) = rest.strip_prefix("//") else {
            return false;
        };
        let authority = after_slashes.split(['/', '?', '#']).next().unwrap_or("");
        return !authority.is_empty() && !authority.bytes().any(|b| b.is_ascii_whitespace());
    }
    true
}

#[cfg(test)]
type OpenUrlTestHook = fn(&str) -> Result<(), NativeOpenUrlError>;

#[cfg(test)]
static OPEN_URL_TEST_HOOK: RwLock<Option<OpenUrlTestHook>> = RwLock::new(None);

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
fn launch_url_with_platform(url: &str) -> Result<(), NativeOpenUrlError> {
    #[cfg(test)]
    if let Some(hook) = *OPEN_URL_TEST_HOOK.read().unwrap_or_else(PoisonError::into_inner) {
        return hook(url);
    }
    let _ = url;
    Err(NativeOpenUrlError::UnsupportedPlatform)
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
fn launch_url_with_platform(url: &str) -> Result<(), NativeOpenUrlError> {
    #[cfg(test)]
    if let Some(hook) = *OPEN_URL_TEST_HOOK.read().unwrap_or_else(PoisonError::into_inner) {
        return hook(url);
    }
    opener::open(url).map_err(|error| NativeOpenUrlError::SpawnProcess(error.to_string()))
}

fn store_native_payload_paths(paths: Option<ApplicationNativePayloadPaths>) {
    *EDITOR_PLAY_NATIVE_PAYLOAD_PATHS
        .write()
        .unwrap_or_else(PoisonError::into_inner) = paths;
}

fn installed_native_payload_paths() -> Option<ApplicationNativePayloadPaths> {
    EDITOR_PLAY_NATIVE_PAYLOAD_PATHS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn active_native_payload_paths() -> Option<ApplicationNativePayloadPaths> {
    if let Some(paths) = installed_native_payload_paths() {
        return Some(paths);
    }

    let executable = std::env::current_exe().ok()?;
    packaged_native_payload_paths(&executable, current_packaged_desktop_layout())
}

fn packaged_native_payload_paths(
    executable: &Path,
    layout: PackagedDesktopLayout,
) -> Option<ApplicationNativePayloadPaths> {
    let executable_directory = executable.parent()?;
    match layout {
        #[cfg(any(target_os = "macos", test))]
        PackagedDesktopLayout::MacOs => {
            // The editor runs from a nested helper app, and nothing ever stages
            // that bundle: answering from its layout would hand a script a
            // plausible path to a directory nobody wrote, which surfaces far
            // away as a missing native library. Refusing lets the managed side
            // report that it was given no directory at all.
            if outer_macos_contents_dir_from_helper_executable(executable).is_some() {
                return None;
            }
            let contents = executable_directory.parent()?;
            Some(ApplicationNativePayloadPaths {
                library_directory: contents.join("Frameworks"),
                resource_directory: contents.join("Resources"),
            })
        }
        #[cfg(any(not(target_os = "macos"), test))]
        PackagedDesktopLayout::Flat => Some(ApplicationNativePayloadPaths {
            library_directory: executable_directory.to_path_buf(),
            resource_directory: executable_directory.to_path_buf(),
        }),
    }
}

#[cfg(target_os = "macos")]
fn current_packaged_desktop_layout() -> PackagedDesktopLayout {
    PackagedDesktopLayout::MacOs
}

#[cfg(not(target_os = "macos"))]
fn current_packaged_desktop_layout() -> PackagedDesktopLayout {
    PackagedDesktopLayout::Flat
}

/// Copy `path` as UTF-8 into `out`, all or nothing. Returns the byte length
/// when it fits, its negation when it does not, and zero for no path.
fn write_path(path: Option<&Path>, out: &mut [MaybeUninit<u8>]) -> i32 {
    let value = path.map(Path::to_string_lossy).unwrap_or_default();
    let required = value.len().min(i32::MAX as usize) as i32;
    if copy_exact(out, value.as_bytes()).is_complete() {
        required
    } else {
        -required
    }
}

#[cfg(test)]
#[path = "../tests/ffi/application/mod.rs"]
mod tests;
