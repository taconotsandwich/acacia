use acacia_ecs::World;
use acacia_paths::AcaciaPaths;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

use super::*;

#[test]
fn quit_requests_first_exit_code() {
    let mut world = World::new();
    world.insert_resource(AppExit::default());
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_application_quit(23), StatusCode::Ok);
    assert_eq!(acacia_application_quit(-17), StatusCode::Ok);
    assert_eq!(world.resource::<AppExit>().exit_code(), Some(23));

    clear_world_ptr();
}

#[test]
fn quit_without_world_returns_internal_error() {
    clear_world_ptr();

    assert_eq!(acacia_application_quit(0), StatusCode::InternalError);
}

#[test]
fn quit_without_exit_resource_returns_internal_error() {
    let mut world = World::new();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_application_quit(0), StatusCode::InternalError);

    clear_world_ptr();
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

#[test]
fn packaged_windows_and_linux_paths_use_the_executable_directory() {
    for executable in ["C:/Games/Alias/Alias.exe", "/opt/alias/Alias"] {
        let paths = packaged_native_payload_paths(
            std::path::Path::new(executable),
            PackagedDesktopLayout::Flat,
        )
        .unwrap();
        let expected = std::path::Path::new(executable).parent().unwrap();

        assert_eq!(paths.library_directory, expected);
        assert_eq!(paths.resource_directory, expected);
    }
}

#[test]
fn editor_play_returns_the_staging_path_when_no_payload_exists() {
    let temp = tempfile::tempdir().unwrap();
    let project_root = temp.path().join("Alias");
    let user_paths = AcaciaPaths::from_root(temp.path().join("user"));
    let expected = user_paths
        .editor_play_user_data_dir(&project_root)
        .join(EDITOR_PLAY_NATIVE_PAYLOAD_DIRECTORY);
    let mut world = World::new();

    install_editor_play_native_payload_paths(&mut world, &project_root, Some(&user_paths)).unwrap();
    assert!(!expected.exists());
    set_world_ptr(&mut world as *mut World);

    assert_eq!(
        read_native_path(acacia_application_native_library_directory),
        expected
    );
    assert_eq!(
        read_native_path(acacia_application_native_resource_directory),
        expected
    );

    clear_world_ptr();
}

fn read_native_path(reader: unsafe extern "C" fn(*mut u8, i32) -> i32) -> std::path::PathBuf {
    let required = unsafe { reader(std::ptr::null_mut(), 0) };
    assert!(required < 0);
    let mut bytes = vec![0_u8; (-required) as usize];
    let written = unsafe { reader(bytes.as_mut_ptr(), bytes.len() as i32) };
    assert_eq!(written as usize, bytes.len());
    std::path::PathBuf::from(std::str::from_utf8(&bytes).unwrap())
}
