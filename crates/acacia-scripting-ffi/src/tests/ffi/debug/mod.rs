use acacia_ecs::world::World;

use acacia_scripting_core::error_buffer::{
    acacia_clear_error, acacia_get_last_error, peek_last_error,
};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::types::FfiColor;
use acacia_scripting_core::{FfiVec3, StatusCode};

use super::*;

unsafe fn log_simple(level: u8, msg: &[u8]) {
    let cat = b"Test";
    let file = b"test.cs";
    unsafe {
        acacia_debug_log(
            level,
            msg.as_ptr(),
            msg.len() as i32,
            cat.as_ptr(),
            cat.len() as i32,
            file.as_ptr(),
            file.len() as i32,
            1,
            0,
        );
    }
}

#[test]
fn debug_log_valid_utf8_does_not_panic() {
    unsafe { log_simple(0, b"hello from script") };
}

#[test]
fn debug_log_warn_level() {
    unsafe { log_simple(1, b"warning message") };
}

#[test]
fn debug_log_error_level() {
    unsafe { log_simple(2, b"error message") };
}

#[test]
fn debug_log_unknown_level_sets_last_error() {
    acacia_clear_error();
    unsafe { log_simple(99, b"unknown level") };
    let mut buf = [0u8; 128];
    let len = unsafe { acacia_get_last_error(buf.as_mut_ptr(), buf.len() as i32) };
    let error = std::str::from_utf8(&buf[..len as usize - 1]).unwrap();
    assert!(error.contains("debug log level"), "error: {error}");
}

#[test]
fn debug_log_null_ptr_does_not_panic() {
    unsafe {
        acacia_debug_log(
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            0,
            0,
        );
    }
}

#[test]
fn debug_log_negative_len_does_not_panic() {
    unsafe {
        acacia_debug_log(
            0,
            b"test".as_ptr(),
            -1,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            0,
            0,
        );
    }
    assert_eq!(peek_last_error(), "msg_ptr: negative length -1");
}

#[test]
fn debug_log_null_category_with_length_names_the_pointer() {
    unsafe {
        acacia_debug_log(
            0,
            b"test".as_ptr(),
            4,
            std::ptr::null(),
            3,
            std::ptr::null(),
            0,
            0,
            0,
        );
    }
    assert_eq!(
        peek_last_error(),
        "category_ptr: null pointer with length 3"
    );
}

#[test]
fn debug_log_zero_len_does_not_panic() {
    unsafe {
        acacia_debug_log(
            0,
            b"test".as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            0,
            0,
        );
    }
}

#[test]
fn debug_log_invalid_utf8_does_not_panic() {
    let bad = [0xFF, 0xFE, 0xFD];
    unsafe {
        acacia_debug_log(
            0,
            bad.as_ptr(),
            bad.len() as i32,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            0,
            0,
        );
    }
    assert_eq!(peek_last_error(), "msg_ptr: invalid UTF-8 at byte 0");
}

#[test]
fn draw_line_adds_to_buffer() {
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        let from = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let to = FfiVec3 {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        };
        let color = FfiColor {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };

        let status = acacia_debug_draw_line(from, to, color, 0.0);
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let buf = world.resource::<DebugDrawBuffer>();
            assert_eq!(buf.lines.len(), 1);
            assert_eq!(buf.lines[0].from, from);
            assert_eq!(buf.lines[0].to, to);
            assert_eq!(buf.lines[0].color, color);
            assert_eq!(buf.lines[0].duration, 0.0);
        });
    })
    .expect("no world is bound");
}

#[test]
fn draw_line_auto_inserts_buffer_resource() {
    let mut world = World::new();
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| assert!(world.get_resource::<DebugDrawBuffer>().is_none()));

        let status = acacia_debug_draw_line(
            FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            FfiVec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            FfiColor {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            1.0,
        );
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| assert!(world.get_resource::<DebugDrawBuffer>().is_some()));
    })
    .expect("no world is bound");
}

#[test]
fn draw_line_multiple_lines_accumulate() {
    let mut world = World::new();
    world.insert_resource(DebugDrawBuffer::default());
    enter_world(&mut world, |scope| {
        let v = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let c = FfiColor {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };

        acacia_debug_draw_line(v, v, c, 0.0);
        acacia_debug_draw_line(v, v, c, 0.0);
        acacia_debug_draw_line(v, v, c, 0.0);

        scope.with_mut(|world| assert_eq!(world.resource::<DebugDrawBuffer>().lines.len(), 3));
    })
    .expect("no world is bound");
}

#[test]
fn draw_line_no_world_returns_internal_error() {
    let v = FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let c = FfiColor {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };
    let status = acacia_debug_draw_line(v, v, c, 0.0);
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn draw_line_rejects_invalid_values_before_world_access() {
    let v = FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let valid_color = FfiColor {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };

    assert_eq!(
        acacia_debug_draw_line(
            FfiVec3 {
                x: f32::NAN,
                y: 0.0,
                z: 0.0,
            },
            v,
            valid_color,
            0.0,
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_debug_draw_line(
            v,
            v,
            FfiColor {
                r: 1.01,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            },
            0.0,
        ),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_debug_draw_line(v, v, valid_color, -0.01),
        StatusCode::InvalidArgument
    );
}
