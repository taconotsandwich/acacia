use acacia_core::engine::EntityBits;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use acacia_ffi_abi::utf8;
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
    acacia_ffi_abi::guard(|| {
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
        let source = match unsafe { utf8(file_ptr, file_len) } {
            Ok("") => acacia_console::LogSource::Engine,
            Ok(file) => acacia_console::LogSource::CSharp {
                file: file.to_string(),
                line,
            },
            Err(err) => {
                if log_collector().is_some() {
                    report("file_ptr", err);
                    return;
                }
                acacia_console::LogSource::Engine
            }
        };
        let context_entity = (context_entity != 0)
            .then(|| acacia_core::Entity::new(context_entity as u32, (context_entity >> 32) as u32));
        write_log(log_level(level), msg, category, source, context_entity);
    })
}

/// The console level of a validated wire level.
fn log_level(level: u8) -> acacia_console::LogLevel {
    match level {
        0 => acacia_console::LogLevel::Log,
        1 => acacia_console::LogLevel::Warning,
        2 => acacia_console::LogLevel::Error,
        3 => acacia_console::LogLevel::Verbose,
        4 => acacia_console::LogLevel::Assert,
        _ => unreachable!("validated debug log level"),
    }
}

/// Write one script log entry: to the console collector when one is
/// registered, and to tracing for stdout and file output. Managed
/// `Debug.Log` reaches it through [`acacia_debug_log`] and Rust `Debug`
/// through its seam, so both languages log alike. An empty `category` is
/// `General`; an error or assert entry carries an empty stack trace.
pub fn write_log(
    level: acacia_console::LogLevel,
    message: &str,
    category: &str,
    source: acacia_console::LogSource,
    context_entity: Option<acacia_core::Entity>,
) {
    let category = if category.is_empty() { "General" } else { category };
    if let Some(sender) = log_collector() {
        sender.send(acacia_console::LogEntry {
            id: 0,
            timestamp_ms: current_timestamp_ms(),
            frame_number: Some(current_frame_number()),
            level,
            category: category.into(),
            message: message.into(),
            source,
            stack_trace: matches!(
                level,
                acacia_console::LogLevel::Error | acacia_console::LogLevel::Assert
            )
            .then(String::new),
            context_entity,
        });
    }
    match level {
        acacia_console::LogLevel::Log => tracing::info!(category = category, "[{category}] {message}"),
        acacia_console::LogLevel::Warning => tracing::warn!(category = category, "[{category}] {message}"),
        acacia_console::LogLevel::Error => tracing::error!(category = category, "[{category}] {message}"),
        acacia_console::LogLevel::Verbose => tracing::trace!(category = category, "[{category}] {message}"),
        acacia_console::LogLevel::Assert => tracing::error!(category = category, "[Assert] {message}"),
    }
}

/// A Rust script's `Debug` line, written by [`write_log`]: `level` in the
/// [`acacia_debug_log`] wire order (0 to 4), its source the script's calling
/// `file` and `line`, its context the `node` the script runs on.
pub fn write_script_log(level: u8, message: &str, category: &str, file: &str, line: u32, node: acacia_core::Entity) {
    let source = acacia_console::LogSource::Rust {
        module: String::new(),
        file: file.to_string(),
        line,
    };
    write_log(log_level(level), message, category, source, Some(node));
}

/// The registered console collector's sender, if any.
fn log_collector() -> Option<acacia_console::LogCollectorSender> {
    LOG_COLLECTOR_SENDER.lock().ok().and_then(|guard| guard.clone())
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
