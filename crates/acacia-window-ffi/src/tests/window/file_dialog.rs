use std::path::PathBuf;

use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ecs::World;
use acacia_ffi_abi::{In, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::types::FfiTextureRef;
use acacia_window::{
    FileDialogFilter, FileDialogOptions, PRIMARY_WINDOW_ID, WindowCommand, WindowCommands, WindowFileDialogs,
    WindowIcons, WindowState, Windows,
};

use super::*;

fn encode_options(options: &FileDialogOptions) -> Vec<u8> {
    fn write_str(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(&(s.len() as u32).to_le_bytes());
        buf.extend_from_slice(s.as_bytes());
    }
    fn write_opt_str(buf: &mut Vec<u8>, s: Option<&str>) {
        match s {
            Some(s) => {
                buf.push(1);
                write_str(buf, s);
            }
            None => buf.push(0),
        }
    }
    let mut buf = Vec::new();
    buf.push(u8::from(options.allow_multiple));
    write_opt_str(&mut buf, options.title.as_deref());
    write_opt_str(&mut buf, options.directory.as_deref());
    write_opt_str(&mut buf, options.default_name.as_deref());
    buf.extend_from_slice(&(options.filters.len() as u32).to_le_bytes());
    for filter in &options.filters {
        write_str(&mut buf, &filter.name);
        buf.extend_from_slice(&(filter.extensions.len() as u32).to_le_bytes());
        for ext in &filter.extensions {
            write_str(&mut buf, ext);
        }
    }
    buf
}

fn decode_paths(bytes: &[u8]) -> Vec<String> {
    let count = u32::from_le_bytes(bytes[0..4].try_into().unwrap()) as usize;
    let mut offset = 4;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let len = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4;
        out.push(std::str::from_utf8(&bytes[offset..offset + len]).unwrap().to_owned());
        offset += len;
    }
    assert_eq!(offset, bytes.len());
    out
}

fn dialog_world(native: bool) -> World {
    let mut world = World::new();
    let state = WindowState::default();
    world.insert_resource(Windows::from_primary(state.clone()));
    world.insert_resource(state);
    world.insert_resource(WindowCommands::default());
    let mut dialogs = WindowFileDialogs::default();
    dialogs.set_native(native);
    world.insert_resource(dialogs);
    world
}

#[test]
fn open_and_save_file_dialog_exports_encode_length_prefixed_utf8_and_busy() {
    let mut world = dialog_world(true);
    enter_world(&mut world, |scope| {
        let options = encode_options(&FileDialogOptions {
            title: Some("Choose Assets".to_owned()),
            directory: Some("/projects".to_owned()),
            default_name: Some("sprite.png".to_owned()),
            filters: vec![
                FileDialogFilter {
                    name: "Images".to_owned(),
                    extensions: vec!["png".to_owned(), "jpg".to_owned()],
                },
                FileDialogFilter {
                    name: "All".to_owned(),
                    extensions: vec!["*".to_owned()],
                },
            ],
            allow_multiple: true,
        });

        let mut handle = 0u64;
        // SAFETY: `options` holds readable bytes for its length.
        let status = unsafe {
            acacia_window_open_file_dialog_async_by_id(
                PRIMARY_WINDOW_ID.value(),
                options.as_ptr(),
                options.len() as i32,
                Out::from(&mut handle),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(handle, 0);
        assert_eq!(acacia_window_file_dialog_async_is_complete(handle), 0);

        // Busy blocks a second open or save on the same window.
        let mut second = 0u64;
        assert_eq!(
            // SAFETY: empty options slice.
            unsafe {
                acacia_window_save_file_dialog_async_by_id(
                    PRIMARY_WINDOW_ID.value(),
                    std::ptr::null(),
                    0,
                    Out::from(&mut second),
                )
            },
            StatusCode::NotReady
        );
        assert_eq!(second, 0);

        // Answer with two UTF-8 paths containing spaces and Unicode.
        scope.with_mut(|world| {
            let asked = world.resource_mut::<WindowFileDialogs>().take_requests();
            assert_eq!(asked.len(), 1);
            assert_eq!(asked[0].title.as_deref(), Some("Choose Assets"));
            assert!(asked[0].multiple);
            assert!(world.resource_mut::<WindowFileDialogs>().finish(
                PRIMARY_WINDOW_ID,
                asked[0].id,
                Ok(Some(vec![
                    PathBuf::from("/tmp/caf\u{00e9} 1.png"),
                    PathBuf::from("/tmp/hero.jpg"),
                ])),
            ));
        });

        assert_eq!(acacia_window_file_dialog_async_is_complete(handle), 1);

        let mut required = 0u32;
        assert_eq!(
            // SAFETY: null query returns required byte length.
            unsafe { acacia_window_file_dialog_async_take(handle, std::ptr::null_mut(), 0, Out::from(&mut required)) },
            StatusCode::Ok
        );
        assert!(required > 0);
        let mut buf = vec![0u8; required as usize];
        let mut written = 0u32;
        assert_eq!(
            // SAFETY: `buf` holds `required` writable bytes.
            unsafe {
                acacia_window_file_dialog_async_take(handle, buf.as_mut_ptr(), required, Out::from(&mut written))
            },
            StatusCode::Ok
        );
        assert_eq!(written, required);
        assert_eq!(
            decode_paths(&buf),
            vec!["/tmp/caf\u{00e9} 1.png".to_owned(), "/tmp/hero.jpg".to_owned()]
        );
        // Handle was released after take.
        assert_eq!(acacia_window_file_dialog_async_is_complete(handle), FFI_ERROR_BOOL);

        // Save dialog dismissed returns 0 written bytes and releases handle.
        let mut save_handle = 0u64;
        assert_eq!(
            // SAFETY: empty options.
            unsafe {
                acacia_window_save_file_dialog_async_by_id(
                    PRIMARY_WINDOW_ID.value(),
                    std::ptr::null(),
                    0,
                    Out::from(&mut save_handle),
                )
            },
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            let asked = world.resource_mut::<WindowFileDialogs>().take_requests();
            assert!(
                world
                    .resource_mut::<WindowFileDialogs>()
                    .finish(PRIMARY_WINDOW_ID, asked[0].id, Ok(None),)
            );
        });
        let mut save_written = 99u32;
        assert_eq!(
            // SAFETY: null query for dismissed result writes 0 and releases handle.
            unsafe {
                acacia_window_file_dialog_async_take(save_handle, std::ptr::null_mut(), 0, Out::from(&mut save_written))
            },
            StatusCode::Ok
        );
        assert_eq!(save_written, 0);
        assert_eq!(acacia_window_file_dialog_async_is_complete(save_handle), FFI_ERROR_BOOL);
    })
    .expect("no world bound");
}

#[test]
fn file_dialog_dispose_works_off_thread_without_bound_world() {
    let mut world = dialog_world(true);
    let mut handle = 0u64;
    enter_world(&mut world, |_| {
        assert_eq!(
            // SAFETY: empty options.
            unsafe {
                acacia_window_open_file_dialog_async_by_id(
                    PRIMARY_WINDOW_ID.value(),
                    std::ptr::null(),
                    0,
                    Out::from(&mut handle),
                )
            },
            StatusCode::Ok
        );
    })
    .expect("no world bound");

    // World is dropped before the background thread disposes the handle,
    // mimicking a CLR finalizer thread running after world teardown.
    drop(world);
    let disposed_status = std::thread::spawn(move || acacia_window_file_dialog_async_dispose(handle))
        .join()
        .expect("finalizer thread did not panic");
    assert_eq!(disposed_status, StatusCode::Ok);
    assert_eq!(
        acacia_window_file_dialog_async_dispose(handle),
        StatusCode::InvalidHandle
    );
}

#[test]
fn file_dialog_refuses_dot_extension_unavailable_host_and_non_utf8_paths() {
    let bad = encode_options(&FileDialogOptions {
        filters: vec![FileDialogFilter {
            name: "Bad".to_owned(),
            extensions: vec![".png".to_owned()],
        }],
        ..FileDialogOptions::default()
    });
    let mut handle = 0u64;
    // Refused even with no world bound.
    assert_eq!(
        // SAFETY: `bad` holds readable bytes.
        unsafe {
            acacia_window_open_file_dialog_async_by_id(
                PRIMARY_WINDOW_ID.value(),
                bad.as_ptr(),
                bad.len() as i32,
                Out::from(&mut handle),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(handle, 0);

    let mut unavailable = dialog_world(false);
    enter_world(&mut unavailable, |_| {
        assert_eq!(
            // SAFETY: empty options.
            unsafe {
                acacia_window_open_file_dialog_async_by_id(
                    PRIMARY_WINDOW_ID.value(),
                    std::ptr::null(),
                    0,
                    Out::from(&mut handle),
                )
            },
            StatusCode::Unsupported
        );
    })
    .expect("no world bound");

    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let mut world = dialog_world(true);
        enter_world(&mut world, |scope| {
            let mut h = 0u64;
            assert_eq!(
                // SAFETY: empty options.
                unsafe {
                    acacia_window_open_file_dialog_async_by_id(
                        PRIMARY_WINDOW_ID.value(),
                        std::ptr::null(),
                        0,
                        Out::from(&mut h),
                    )
                },
                StatusCode::Ok
            );
            scope.with_mut(|world| {
                let asked = world.resource_mut::<WindowFileDialogs>().take_requests();
                let invalid = PathBuf::from(OsString::from_vec(vec![b'/', 0xff, 0xfe]));
                assert!(world.resource_mut::<WindowFileDialogs>().finish(
                    PRIMARY_WINDOW_ID,
                    asked[0].id,
                    Ok(Some(vec![PathBuf::from("/ok.txt"), invalid])),
                ));
            });
            let mut written = 0u32;
            assert_eq!(
                // SAFETY: null query.
                unsafe { acacia_window_file_dialog_async_take(h, std::ptr::null_mut(), 0, Out::from(&mut written)) },
                StatusCode::InvalidArgument
            );
            assert!(peek_last_error().contains("UTF-8"));
        })
        .expect("no world bound");
    }
}

#[test]
fn keep_screen_awake_and_set_icon_exports_match_engine_rules() {
    let mut world = dialog_world(false);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_window_get_keep_screen_awake_by_id(PRIMARY_WINDOW_ID.value()), 0);
        assert_eq!(acacia_window_get_keep_screen_awake_by_id(999), FFI_ERROR_BOOL);
        assert_eq!(
            acacia_window_set_keep_screen_awake_by_id(PRIMARY_WINDOW_ID.value(), 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_window_set_keep_screen_awake_by_id(PRIMARY_WINDOW_ID.value(), 1),
            StatusCode::Ok
        );
        // Applied state stays 0 until backend applies it.
        assert_eq!(acacia_window_get_keep_screen_awake_by_id(PRIMARY_WINDOW_ID.value()), 0);
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<WindowCommands>().queue,
                vec![WindowCommand::SetKeepScreenAwake {
                    id: PRIMARY_WINDOW_ID,
                    keep_awake: true,
                }]
            );
            world.resource_mut::<WindowCommands>().queue.clear();
        });

        // SetIcon without rendering resolver: render texture -> InvalidArgument,
        // runtime texture -> Unsupported, nil -> Ok.
        let render_ffi = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(1)));
        assert_eq!(
            acacia_window_set_icon_by_id(PRIMARY_WINDOW_ID.value(), In::from(&render_ffi)),
            StatusCode::InvalidArgument
        );
        let runtime_ffi = FfiTextureRef::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(7)));
        assert_eq!(
            acacia_window_set_icon_by_id(PRIMARY_WINDOW_ID.value(), In::from(&runtime_ffi)),
            StatusCode::Unsupported
        );
        let nil_ffi = FfiTextureRef::from(acacia_core::TextureRef::nil());
        assert_eq!(
            acacia_window_set_icon_by_id(PRIMARY_WINDOW_ID.value(), In::from(&nil_ffi)),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert_eq!(
                world.resource::<WindowCommands>().queue,
                vec![WindowCommand::SetIcon {
                    id: PRIMARY_WINDOW_ID,
                    icon: None,
                }]
            );
            let mut icons = WindowIcons::default();
            icons.enable_resolver();
            world.insert_resource(icons);
        });
        assert_eq!(
            acacia_window_set_icon_by_id(PRIMARY_WINDOW_ID.value(), In::from(&runtime_ffi)),
            StatusCode::Ok
        );
        scope.with_mut(|world| {
            assert!(world.resource::<WindowIcons>().has_pending());
        });
    })
    .expect("no world bound");
}

#[test]
fn full_handle_table_cancels_request_instead_of_orphaning_dialog() {
    use acacia_window::engine::open_window_file_dialog;

    use crate::file_dialog::start_file_dialog_op_with_insert;

    let mut world = dialog_world(true);
    enter_world(&mut world, |scope| {
        let mut handle = 0u64;
        // SAFETY: empty options slice and valid `Out` pointer.
        let status = unsafe {
            start_file_dialog_op_with_insert(
                PRIMARY_WINDOW_ID,
                std::ptr::null(),
                0,
                Out::from(&mut handle),
                |world, options| open_window_file_dialog(world, PRIMARY_WINDOW_ID, options),
                |_op| {
                    acacia_scripting_core::error_buffer::set_last_error(
                        "every window file dialog operation handle is in use",
                    );
                    0
                },
            )
        };
        assert_eq!(status, StatusCode::InternalError);
        assert_eq!(handle, 0);
        assert!(peek_last_error().contains("handle is in use"));

        // No orphaned request may remain queued, and the window must not stay busy.
        scope.with_mut(|world| {
            assert!(
                !world.resource::<WindowFileDialogs>().has_pending_requests(),
                "full handle table must cancel the queued dialog request"
            );
            assert!(world.resource_mut::<WindowFileDialogs>().take_requests().is_empty());
        });

        let mut next_handle = 0u64;
        // SAFETY: empty options slice.
        let next_status = unsafe {
            acacia_window_open_file_dialog_async_by_id(
                PRIMARY_WINDOW_ID.value(),
                std::ptr::null(),
                0,
                Out::from(&mut next_handle),
            )
        };
        assert_eq!(
            next_status,
            StatusCode::Ok,
            "window must not remain FileDialogBusy after handle-table exhaustion"
        );
        assert_ne!(next_handle, 0);
        assert_eq!(acacia_window_file_dialog_async_dispose(next_handle), StatusCode::Ok);
    })
    .expect("no world bound");
}
