#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use acacia_scripting_core::abi::utf8;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;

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
/// Each pointer must cover its length in bytes.
///
/// A negative length, or a null pointer with a nonzero length, is refused with
/// the last error set and nothing is logged. Only a registered log collector
/// reads `file_ptr`, so without one that pair is not checked.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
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
    acacia_scripting_core::abi::guard(|| {
        if !matches!(level, 0..=4) {
            set_last_error("debug log level must be in range 0..4");
            return;
        }
        // SAFETY: C# passes `msg_ptr` as `msg_len` readable bytes.
        let msg = match unsafe { utf8(msg_ptr, msg_len) } {
            Ok(msg) => msg,
            Err(err) => {
                report("msg_ptr", err);
                return;
            }
        };
        // SAFETY: C# passes `category_ptr` as `category_len` readable bytes.
        let category = match unsafe { utf8(category_ptr, category_len) } {
            Ok(category) => category,
            Err(err) => {
                report("category_ptr", err);
                return;
            }
        };
        // SAFETY: C# passes `file_ptr` as `file_len` readable bytes. Only the log
        // collector uses the file, so its error is reported there.
        let file = unsafe { utf8(file_ptr, file_len) };

        // Push to the log collector if one is registered.
        let sender = LOG_COLLECTOR_SENDER.lock().ok().and_then(|guard| guard.clone());
        if let Some(sender) = sender {
            let file = match file {
                Ok(file) => file,
                Err(err) => {
                    report("file_ptr", err);
                    return;
                }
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
    })
}

/// Global log collector sender, initialized when the scripting runtime starts.
static LOG_COLLECTOR_SENDER: std::sync::Mutex<Option<acacia_console::LogCollectorSender>> = std::sync::Mutex::new(None);

/// Session start time for computing log timestamps.
static SESSION_START: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

/// Current frame number, updated each tick by the engine.
static CURRENT_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Compute timestamp_ms relative to session start.
fn current_timestamp_ms() -> f64 {
    SESSION_START
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|start| start.elapsed().as_secs_f64() * 1000.0))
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
        *start = Some(Instant::now());
    }
    CURRENT_FRAME.store(0, std::sync::atomic::Ordering::Relaxed);
    receiver
}
