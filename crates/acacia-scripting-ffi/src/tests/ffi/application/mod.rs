use acacia_app::{FrameRenderMode, FrameUpdateMode};
use acacia_ecs::World;
use acacia_paths::AcaciaPaths;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

/// The installed payload paths are process state, so every case that installs a
/// session runs one at a time.
fn native_payload_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn quit_requests_first_exit_code() {
    let mut world = World::new();
    world.insert_resource(AppExit::default());
    enter_world(&mut world, |scope| {
        assert!(!acacia_application_is_exited());
        assert_eq!(acacia_application_quit(23), StatusCode::Ok);
        assert!(acacia_application_is_exited());
        assert_eq!(acacia_application_quit(-17), StatusCode::Ok);
        scope.with_mut(|world| assert_eq!(world.resource::<AppExit>().exit_code(), Some(23)));
    })
    .expect("no world is bound");
}

#[test]
fn quit_without_world_returns_internal_error() {
    assert_eq!(acacia_application_quit(0), StatusCode::InternalError);
}

#[test]
fn quit_without_exit_resource_returns_internal_error() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_application_quit(0), StatusCode::InternalError);
    })
    .expect("no world is bound");
}

#[test]
fn frame_modes_and_requests_share_typed_demand_state() {
    let mut world = World::new();
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    demand.take_work();
    world.insert_resource(demand.clone());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_application_get_frame_update_mode(), 1);
        assert_eq!(acacia_application_get_frame_render_mode(), 1);
        assert_eq!(acacia_application_request_update(), StatusCode::Ok);
        assert_eq!(
            demand.take_work(),
            acacia_app::FrameWork {
                update: true,
                render: false,
                timed: false,
            }
        );
        assert_eq!(acacia_application_request_render(), StatusCode::Ok);
        assert_eq!(
            demand.take_work(),
            acacia_app::FrameWork {
                update: false,
                render: true,
                timed: false,
            }
        );
        assert_eq!(acacia_application_request_frame(), StatusCode::Ok);
        assert_eq!(
            demand.take_work(),
            acacia_app::FrameWork {
                update: true,
                render: true,
                timed: false,
            }
        );

        assert_eq!(acacia_application_set_frame_update_mode(0), StatusCode::Ok);
        assert_eq!(acacia_application_set_frame_render_mode(0), StatusCode::Ok);
        assert_eq!(demand.update_mode(), FrameUpdateMode::Continuous);
        assert_eq!(demand.render_mode(), FrameRenderMode::Continuous);
    })
    .expect("no world is bound");
}

#[test]
fn frame_mode_setters_reject_unknown_values() {
    let mut world = World::new();
    world.insert_resource(FrameDemand::default());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_application_set_frame_update_mode(2), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_application_set_frame_render_mode(u8::MAX),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn frame_requests_report_missing_demand() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_application_get_frame_update_mode(), u8::MAX);
        assert_eq!(acacia_application_get_frame_render_mode(), u8::MAX);
        assert_eq!(acacia_application_request_frame(), StatusCode::InternalError);
    })
    .expect("no world is bound");
}

#[test]
fn the_frame_rate_cap_reads_and_writes_the_player_settings() {
    let mut world = World::new();
    world.insert_resource(PlayerSettings::default());
    enter_world(&mut world, |scope| {
        let mut rate = 0;
        assert_eq!(
            acacia_application_get_target_frame_rate((&mut rate).into()),
            StatusCode::Ok
        );
        assert_eq!(rate, -1);
        assert_eq!(acacia_application_set_target_frame_rate(48), StatusCode::Ok);
        assert_eq!(
            acacia_application_get_target_frame_rate((&mut rate).into()),
            StatusCode::Ok
        );
        assert_eq!(rate, 48);
        scope.with_mut(|world| assert_eq!(world.resource::<PlayerSettings>().target_frame_rate, 48));
    })
    .expect("no world is bound");
}

#[test]
fn the_frame_rate_cap_needs_player_settings_and_an_output() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        let mut rate = 7;
        assert_eq!(
            acacia_application_get_target_frame_rate((&mut rate).into()),
            StatusCode::InternalError
        );
        assert_eq!(rate, 7);
        assert_eq!(peek_last_error(), MISSING_PLAYER_SETTINGS);
        assert_eq!(acacia_application_set_target_frame_rate(30), StatusCode::InternalError);
    })
    .expect("no world is bound");
    world.insert_resource(PlayerSettings::default());
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_application_get_target_frame_rate(acacia_ffi_abi::Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn packaged_macos_paths_follow_the_application_bundle() {
    let paths = packaged_native_payload_paths(
        std::path::Path::new("/Applications/Alias.app/Contents/MacOS/Alias"),
        PackagedDesktopLayout::MacOs,
    )
    .unwrap();

    assert_eq!(
        paths.library_directory,
        std::path::Path::new("/Applications/Alias.app/Contents/Frameworks")
    );
    assert_eq!(
        paths.resource_directory,
        std::path::Path::new("/Applications/Alias.app/Contents/Resources")
    );
}

/// The editor is a nested helper app, and its `Contents/Frameworks` is never
/// staged. Answering with it is what turned "no payload was published" into a
/// script failing on a missing native library somewhere else entirely, so the
/// packaged layout has to refuse a helper executable outright.
#[test]
fn packaged_macos_paths_refuse_a_nested_helper_app() {
    assert_eq!(
        packaged_native_payload_paths(
            std::path::Path::new(
                "/Applications/Acacia.app/Contents/Library/Helpers/Acacia Editor.app/Contents/MacOS/Acacia Editor",
            ),
            PackagedDesktopLayout::MacOs,
        ),
        None
    );
    assert_eq!(write_path(None, &mut []), 0);
}

#[test]
fn packaged_windows_and_linux_paths_use_the_executable_directory() {
    for executable in ["C:/Games/Alias/Alias.exe", "/opt/alias/Alias"] {
        let paths =
            packaged_native_payload_paths(std::path::Path::new(executable), PackagedDesktopLayout::Flat).unwrap();
        let expected = std::path::Path::new(executable).parent().unwrap();

        assert_eq!(paths.library_directory, expected);
        assert_eq!(paths.resource_directory, expected);
    }
}

/// No world is bound here on purpose: the staged directory belongs to the
/// process, so the getters must answer with it whatever the scripting thread
/// currently points at.
#[test]
fn editor_play_returns_the_staging_path_when_no_payload_exists() {
    let _serialized = native_payload_lock();
    let temp = tempfile::tempdir().unwrap();
    let project_root = temp.path().join("Alias");
    let user_paths = AcaciaPaths::from_root(temp.path().join("user"));
    let expected = user_paths
        .project_state_dir(&project_root)
        .join("editor")
        .join(EDITOR_PLAY_NATIVE_PAYLOAD_DIRECTORY);

    let installed = install_editor_play_native_payload_paths(&project_root, Some(&user_paths)).unwrap();
    assert!(!expected.exists());

    assert_eq!(read_native_path(acacia_application_native_library_directory), expected);
    assert_eq!(read_native_path(acacia_application_native_resource_directory), expected);

    drop(installed);
}

#[test]
fn dropping_the_session_guard_clears_the_installed_paths() {
    let _serialized = native_payload_lock();
    let temp = tempfile::tempdir().unwrap();
    let project_root = temp.path().join("Alias");
    let user_paths = AcaciaPaths::from_root(temp.path().join("user"));

    let installed = install_editor_play_native_payload_paths(&project_root, Some(&user_paths)).unwrap();
    assert!(installed_native_payload_paths().is_some());

    drop(installed);

    assert_eq!(installed_native_payload_paths(), None);
}

/// A negative capacity is reported by name and still answers with the negated
/// required length, as before.
#[test]
fn native_directories_name_a_negative_capacity() {
    let _serialized = native_payload_lock();
    let temp = tempfile::tempdir().unwrap();
    let project_root = temp.path().join("Alias");
    let user_paths = AcaciaPaths::from_root(temp.path().join("user"));
    let installed = install_editor_play_native_payload_paths(&project_root, Some(&user_paths)).unwrap();
    let expected = editor_play_native_payload_dir(&user_paths, &project_root);
    let required = -(expected.to_string_lossy().len() as i32);
    let mut bytes = [0_u8; 4];

    for reader in [
        acacia_application_native_library_directory as unsafe extern "C" fn(*mut u8, i32) -> i32,
        acacia_application_native_resource_directory,
    ] {
        // SAFETY: `bytes` is writable; the negative capacity is rejected before any write.
        assert_eq!(unsafe { reader(bytes.as_mut_ptr(), -1) }, required);
        assert_eq!(peek_last_error(), "out_buf: negative length -1");
    }
    assert_eq!(bytes, [0; 4]);

    drop(installed);
}

fn read_native_path(reader: unsafe extern "C" fn(*mut u8, i32) -> i32) -> std::path::PathBuf {
    // SAFETY: a null buffer with capacity zero is a length query.
    let required = unsafe { reader(std::ptr::null_mut(), 0) };
    assert!(required < 0);
    let mut bytes = vec![0_u8; (-required) as usize];
    // SAFETY: `bytes` holds `bytes.len()` writable bytes.
    let written = unsafe { reader(bytes.as_mut_ptr(), bytes.len() as i32) };
    assert_eq!(written as usize, bytes.len());
    std::path::PathBuf::from(std::str::from_utf8(&bytes).unwrap())
}

fn open_url_hook_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct OpenUrlHookGuard;

impl OpenUrlHookGuard {
    fn install(hook: OpenUrlTestHook) -> Self {
        *OPEN_URL_TEST_HOOK.write().unwrap_or_else(PoisonError::into_inner) = Some(hook);
        Self
    }
}

impl Drop for OpenUrlHookGuard {
    fn drop(&mut self) {
        *OPEN_URL_TEST_HOOK.write().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

#[test]
fn open_url_accepts_absolute_urls_of_any_scheme_via_hook_without_launching_browser() {
    let _serialized = open_url_hook_lock();
    static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    SEEN.lock().unwrap().clear();
    let _guard = OpenUrlHookGuard::install(|url| {
        SEEN.lock().unwrap().push(url.to_owned());
        Ok(())
    });

    for url in [
        "https://example.com/docs",
        "http://localhost:8080/health",
        "mailto:support@example.com",
        "steam://run/42",
        "custom+v1://open/item",
    ] {
        // SAFETY: `url` points to valid UTF-8 bytes of `url.len()` length.
        let status = unsafe { acacia_application_open_url(url.as_ptr(), url.len() as i32) };
        assert_eq!(status, StatusCode::Ok, "failed for {url}");
    }

    assert_eq!(
        *SEEN.lock().unwrap(),
        vec![
            "https://example.com/docs",
            "http://localhost:8080/health",
            "mailto:support@example.com",
            "steam://run/42",
            "custom+v1://open/item",
        ]
    );
}

#[test]
fn open_url_rejects_relative_and_malformed_urls_before_platform_launch() {
    let _serialized = open_url_hook_lock();
    let _guard = OpenUrlHookGuard::install(|_| panic!("invalid URL must not reach platform launcher"));

    for invalid in [
        "",
        "relative/path",
        "/abs/path",
        "https:",
        "https://",
        "http:///no-host",
        "1bad://example.com",
        "https://example.com\nnewline",
    ] {
        assert_eq!(
            open_url(invalid),
            Err(NativeOpenUrlError::InvalidUrl),
            "for {invalid:?}"
        );
        // SAFETY: `invalid` points to valid UTF-8 bytes of `invalid.len()` length.
        let status = unsafe { acacia_application_open_url(invalid.as_ptr(), invalid.len() as i32) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), INVALID_OPEN_URL_MESSAGE);
    }

    // SAFETY: null pointer with non-zero length is rejected by `utf8`.
    let null_status = unsafe { acacia_application_open_url(std::ptr::null(), 4) };
    assert_eq!(null_status, StatusCode::InvalidArgument);
}

#[test]
fn open_url_maps_unsupported_and_launch_errors() {
    let _serialized = open_url_hook_lock();
    let url = "https://example.com";

    {
        let _guard = OpenUrlHookGuard::install(|_| Err(NativeOpenUrlError::UnsupportedPlatform));
        // SAFETY: `url` is valid UTF-8.
        let status = unsafe { acacia_application_open_url(url.as_ptr(), url.len() as i32) };
        assert_eq!(status, StatusCode::Unsupported);
        assert_eq!(peek_last_error(), UNSUPPORTED_OPEN_URL_MESSAGE);
    }

    {
        let _guard = OpenUrlHookGuard::install(|_| Err(NativeOpenUrlError::SpawnProcess("no handler".to_owned())));
        // SAFETY: `url` is valid UTF-8.
        let status = unsafe { acacia_application_open_url(url.as_ptr(), url.len() as i32) };
        assert_eq!(status, StatusCode::InternalError);
        assert_eq!(peek_last_error(), "no handler");
    }
}
