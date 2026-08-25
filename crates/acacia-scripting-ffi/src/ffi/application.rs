use std::path::{Path, PathBuf};

use acacia_app::AppExit;
use acacia_ecs::{Resource, World};
use acacia_paths::{AcaciaPathError, AcaciaPaths};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access;
use acacia_scripting_core::StatusCode;

const EDITOR_PLAY_NATIVE_PAYLOAD_DIRECTORY: &str = "native-payload";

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

impl Resource for ApplicationNativePayloadPaths {}

/// The directory an editor-play session stages a project's declared native
/// libraries and resources into.
///
/// Whoever writes that payload and the managed `Application.NativeLibraryDirectory`
/// that reads it have to name the same directory, so both go through here
/// rather than each rebuilding the path from its own parts.
pub fn editor_play_native_payload_dir(user_paths: &AcaciaPaths, project_root: &Path) -> PathBuf {
    user_paths
        .editor_play_user_data_dir(project_root)
        .join(EDITOR_PLAY_NATIVE_PAYLOAD_DIRECTORY)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PackagedDesktopLayout {
    #[cfg(any(target_os = "macos", test))]
    MacOs,
    #[cfg(any(not(target_os = "macos"), test))]
    Flat,
}

/// Install the native payload paths for managed scripts running in editor play.
pub fn install_editor_play_native_payload_paths(
    world: &mut World,
    project_root: &Path,
    user_paths: Option<&AcaciaPaths>,
) -> Result<(), AcaciaPathError> {
    let discovered_paths;
    let user_paths = match user_paths {
        Some(paths) => paths,
        None => {
            discovered_paths = AcaciaPaths::discover()?;
            &discovered_paths
        }
    };
    world.insert_resource(ApplicationNativePayloadPaths::editor_play(
        user_paths,
        project_root,
    ));
    Ok(())
}

#[no_mangle]
pub extern "C" fn acacia_application_quit(exit_code: i32) -> StatusCode {
    match access::read_resource::<AppExit, _>(|exit| exit.request_with_code(exit_code)) {
        Ok(()) => StatusCode::Ok,
        Err(status) => {
            set_last_error("application exit resource is unavailable");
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
#[no_mangle]
pub unsafe extern "C" fn acacia_application_native_library_directory(
    out_buf: *mut u8,
    out_capacity: i32,
) -> i32 {
    let paths = active_native_payload_paths();
    unsafe {
        write_path(
            paths
                .as_ref()
                .map(|paths| paths.library_directory.as_path()),
            out_buf,
            out_capacity,
        )
    }
}

/// Return the native-resource directory as UTF-8.
///
/// A null or undersized buffer returns the negated required byte length. An
/// empty result returns zero. The caller owns the output buffer.
///
/// # Safety
///
/// `out_buf` must be null or point to at least `out_capacity` writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_application_native_resource_directory(
    out_buf: *mut u8,
    out_capacity: i32,
) -> i32 {
    let paths = active_native_payload_paths();
    unsafe {
        write_path(
            paths
                .as_ref()
                .map(|paths| paths.resource_directory.as_path()),
            out_buf,
            out_capacity,
        )
    }
}

fn active_native_payload_paths() -> Option<ApplicationNativePayloadPaths> {
    if let Some(Some(paths)) =
        access::read_resource_optional::<ApplicationNativePayloadPaths, _>(Clone::clone)
    {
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

unsafe fn write_path(path: Option<&Path>, out_buf: *mut u8, out_capacity: i32) -> i32 {
    let value = path.map(Path::to_string_lossy).unwrap_or_default();
    write_utf8(&value, out_buf, out_capacity)
}

unsafe fn write_utf8(value: &str, out_buf: *mut u8, out_capacity: i32) -> i32 {
    let bytes = value.as_bytes();
    let required = bytes.len().min(i32::MAX as usize) as i32;
    if required == 0 {
        return 0;
    }
    if out_capacity < 0 || out_buf.is_null() || out_capacity < required {
        return -required;
    }

    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, required as usize);
    }
    required
}

#[cfg(test)]
#[path = "../tests/ffi/application/mod.rs"]
mod tests;
