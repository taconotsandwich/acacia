use acacia_ecs::resource::Resource;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::StatusCode;

/// FFI-safe RGBA color.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// A debug draw line with color and lifetime.
#[derive(Clone, Debug)]
pub struct DebugLine {
    pub from: FfiVec3,
    pub to: FfiVec3,
    pub color: FfiColor,
    pub duration: f32,
}

/// Resource that accumulates debug draw lines for the current frame.
#[derive(Default)]
pub struct DebugDrawBuffer {
    pub lines: Vec<DebugLine>,
}

impl Resource for DebugDrawBuffer {}

/// Log a message at the given level with category, source location, and
/// optional context entity.
///
/// Levels: 0 = Log, 1 = Warning, 2 = Error, 3 = Verbose, 4 = Assert.
///
/// String parameters use pointer+length pairs (not null-terminated). A null
/// pointer with length 0 is treated as an empty string.
///
/// # Safety
///
/// All pointer+length pairs must point to valid UTF-8 bytes, or be null
/// with length 0.
#[no_mangle]
pub unsafe extern "C" fn acacia_debug_log(
    level: u8,
    msg_ptr: *const u8,
    msg_len: i32,
    category_ptr: *const u8,
    category_len: i32,
    file_ptr: *const u8,
    file_len: i32,
    line: u32,
    context_entity: u64,
) {
    if !matches!(level, 0..=4) {
        set_last_error("debug log level must be in range 0..4");
        return;
    }
    let Some(msg) = read_str(msg_ptr, msg_len, "message") else {
        return;
    };
    let Some(category) = read_str(category_ptr, category_len, "category") else {
        return;
    };

    // Push to the log collector if one is registered.
    let sender = LOG_COLLECTOR_SENDER
        .lock()
        .ok()
        .and_then(|guard| guard.clone());
    if let Some(sender) = sender {
        let Some(file) = read_str(file_ptr, file_len, "file") else {
            return;
        };
        let source = if file.is_empty() {
            acacia_console::LogSource::Engine
        } else {
            acacia_console::LogSource::CSharp {
                file: file.to_string(),
                line,
            }
        };
        let log_level = match level {
            0 => acacia_console::LogLevel::Log,
            1 => acacia_console::LogLevel::Warning,
            2 => acacia_console::LogLevel::Error,
            3 => acacia_console::LogLevel::Verbose,
            4 => acacia_console::LogLevel::Assert,
            _ => unreachable!("validated debug log level"),
        };
        let entry = acacia_console::LogEntry {
            id: 0,
            timestamp_ms: current_timestamp_ms(),
            frame_number: current_frame_number(),
            level: log_level,
            category: if category.is_empty() {
                "General".into()
            } else {
                category.into()
            },
            message: msg.into(),
            source,
            stack_trace: if level == 2 || level == 4 {
                Some(String::new())
            } else {
                None
            },
            context_entity: if context_entity == 0 {
                None
            } else {
                // Interpret the raw u64 as an Entity handle.
                Some(acacia_core::Entity::new(
                    context_entity as u32,
                    (context_entity >> 32) as u32,
                ))
            },
        };
        sender.send(entry);
    }

    // Also log via tracing for stdout/file output.
    match level {
        0 => tracing::info!(category = category, "[{category}] {msg}"),
        1 => tracing::warn!(category = category, "[{category}] {msg}"),
        2 => tracing::error!(category = category, "[{category}] {msg}"),
        3 => tracing::trace!(category = category, "[{category}] {msg}"),
        4 => tracing::error!(category = category, "[Assert] {msg}"),
        _ => unreachable!("validated debug log level"),
    }
}

/// Read a UTF-8 string from a pointer+length pair. Null with length 0 is empty.
unsafe fn read_str<'a>(ptr: *const u8, len: i32, label: &str) -> Option<&'a str> {
    if len < 0 {
        set_last_error(&format!("{label} length must be non-negative"));
        return None;
    }
    if ptr.is_null() {
        if len == 0 {
            return Some("");
        }
        set_last_error(&format!(
            "{label} pointer must not be null when length is non-zero"
        ));
        return None;
    }
    if len == 0 {
        return Some("");
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len as usize) };
    match std::str::from_utf8(bytes) {
        Ok(value) => Some(value),
        Err(_) => {
            set_last_error(&format!("{label} must be valid UTF-8"));
            None
        }
    }
}

fn vec3_is_finite(v: FfiVec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn color_is_unit(color: FfiColor) -> bool {
    [color.r, color.g, color.b, color.a]
        .into_iter()
        .all(|component| component.is_finite() && (0.0..=1.0).contains(&component))
}

/// Global log collector sender, initialized when the scripting runtime starts.
static LOG_COLLECTOR_SENDER: std::sync::Mutex<Option<acacia_console::LogCollectorSender>> =
    std::sync::Mutex::new(None);

/// Session start time for computing log timestamps.
static SESSION_START: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Current frame number, updated each tick by the engine.
static CURRENT_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Compute timestamp_ms relative to session start.
fn current_timestamp_ms() -> f64 {
    SESSION_START
        .lock()
        .ok()
        .and_then(|guard| {
            guard
                .as_ref()
                .map(|start| start.elapsed().as_secs_f64() * 1000.0)
        })
        .unwrap_or(0.0)
}

/// Get the current frame number.
fn current_frame_number() -> u64 {
    CURRENT_FRAME.load(std::sync::atomic::Ordering::Relaxed)
}

/// Update the current frame number. Called by the engine each tick.
pub fn set_current_frame(frame: u64) {
    CURRENT_FRAME.store(frame, std::sync::atomic::Ordering::Relaxed);
}

/// Initialize the log collector sender. Called once when the scripting runtime
/// starts up. Returns the receiver end for the editor to drain.
pub fn init_log_collector() -> acacia_console::LogCollectorReceiver {
    let (sender, receiver) = acacia_console::LogCollector::channel();
    if let Ok(mut registered) = LOG_COLLECTOR_SENDER.lock() {
        *registered = Some(sender);
    }
    if let Ok(mut start) = SESSION_START.lock() {
        *start = Some(std::time::Instant::now());
    }
    CURRENT_FRAME.store(0, std::sync::atomic::Ordering::Relaxed);
    receiver
}

/// Draw a debug line in 3D space.
///
/// The line is stored in a `DebugDrawBuffer` resource on the World and persists
/// for `duration` seconds (0 = single frame).
#[no_mangle]
pub extern "C" fn acacia_debug_draw_line(
    from: FfiVec3,
    to: FfiVec3,
    color: FfiColor,
    duration: f32,
) -> StatusCode {
    if !vec3_is_finite(from) {
        set_last_error("debug line start must contain only finite values");
        return StatusCode::InvalidArgument;
    }
    if !vec3_is_finite(to) {
        set_last_error("debug line end must contain only finite values");
        return StatusCode::InvalidArgument;
    }
    if !color_is_unit(color) {
        set_last_error("debug line color components must be finite and in range 0..1");
        return StatusCode::InvalidArgument;
    }
    if !duration.is_finite() || duration < 0.0 {
        set_last_error("debug line duration must be finite and non-negative");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        if world.get_resource::<DebugDrawBuffer>().is_none() {
            world.insert_resource(DebugDrawBuffer::default());
        }
        world
            .resource_mut::<DebugDrawBuffer>()
            .lines
            .push(DebugLine {
                from,
                to,
                color,
                duration,
            });
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use acacia_scripting_core::error_buffer::{acacia_clear_error, acacia_get_last_error};
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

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
    }

    #[test]
    fn draw_line_adds_to_buffer() {
        let mut world = World::new();
        set_world_ptr(&mut world as *mut World);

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

        let buf = world.resource::<DebugDrawBuffer>();
        assert_eq!(buf.lines.len(), 1);
        assert_eq!(buf.lines[0].from, from);
        assert_eq!(buf.lines[0].to, to);
        assert_eq!(buf.lines[0].color, color);
        assert_eq!(buf.lines[0].duration, 0.0);

        clear_world_ptr();
    }

    #[test]
    fn draw_line_auto_inserts_buffer_resource() {
        let mut world = World::new();
        set_world_ptr(&mut world as *mut World);

        assert!(world.get_resource::<DebugDrawBuffer>().is_none());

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
        assert!(world.get_resource::<DebugDrawBuffer>().is_some());

        clear_world_ptr();
    }

    #[test]
    fn draw_line_multiple_lines_accumulate() {
        let mut world = World::new();
        world.insert_resource(DebugDrawBuffer::default());
        set_world_ptr(&mut world as *mut World);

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

        assert_eq!(world.resource::<DebugDrawBuffer>().lines.len(), 3);

        clear_world_ptr();
    }

    #[test]
    fn draw_line_no_world_returns_internal_error() {
        clear_world_ptr();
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
        clear_world_ptr();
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
}
