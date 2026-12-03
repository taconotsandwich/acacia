// With `env-filter` (ordinary consumers and dev game builds) the boot
// subscriber honors `RUST_LOG`, falling back to `info`. Without it (shipped
// release games, where nothing sets `RUST_LOG` and the matcher stack would
// link regex-automata + regex-syntax for nothing) it applies the same `info`
// ceiling as a plain level filter.
#[cfg(all(feature = "env-filter", not(all(feature = "tracing-max-off", not(debug_assertions)))))]
macro_rules! with_boot_filter {
    ($builder:expr) => {
        $builder.with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
    };
}
#[cfg(all(
    not(feature = "env-filter"),
    not(all(feature = "tracing-max-off", not(debug_assertions)))
))]
macro_rules! with_boot_filter {
    ($builder:expr) => {
        $builder.with_max_level(tracing_subscriber::filter::LevelFilter::INFO)
    };
}

#[cfg(all(feature = "tracing-max-off", not(debug_assertions)))]
pub fn init_logging() {
    // Release tracing call sites are compiled out, so no subscriber is needed.
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "android"),
    not(all(feature = "tracing-max-off", not(debug_assertions)))
))]
pub fn init_logging() {
    use std::io::IsTerminal;
    use tracing_subscriber::util::SubscriberInitExt;
    // Colour only a terminal: output sent to a file or a pipe, such as the
    // log the launcher keeps for each editor it starts, is read as text.
    let subscriber = with_boot_filter!(tracing_subscriber::fmt())
        .with_ansi(std::io::stdout().is_terminal())
        .finish();
    #[cfg(feature = "application")]
    let subscriber = {
        use tracing_subscriber::layer::SubscriberExt;
        subscriber.with(acacia_console::ConsoleTracingLayer::subscribed(
            application_logs().clone(),
        ))
    };
    let _ = subscriber.try_init();
}

#[cfg(feature = "application")]
fn application_logs() -> &'static acacia_console::ConsoleLogSubscriptions {
    static SUBSCRIPTIONS: std::sync::OnceLock<acacia_console::ConsoleLogSubscriptions> = std::sync::OnceLock::new();
    SUBSCRIPTIONS.get_or_init(Default::default)
}

#[cfg(feature = "application")]
pub(crate) fn subscribe_logs(sender: acacia_console::LogCollectorSender) -> acacia_console::ConsoleLogSubscription {
    application_logs().subscribe(sender)
}

// On Android stdout/stderr are discarded, so route `tracing` through the
// system log (`liblog`) where it surfaces in `adb logcat`.
#[cfg(all(target_os = "android", not(all(feature = "tracing-max-off", not(debug_assertions)))))]
pub fn init_logging() {
    let _ = with_boot_filter!(tracing_subscriber::fmt())
        .with_ansi(false)
        .with_writer(logcat::MakeLogcatWriter)
        .try_init();
}

#[cfg(all(target_arch = "wasm32", not(all(feature = "tracing-max-off", not(debug_assertions)))))]
pub fn init_logging() {
    let _ = with_boot_filter!(tracing_subscriber::fmt())
        .with_ansi(false)
        .without_time()
        .with_writer(web_console::MakeWebConsoleWriter)
        .try_init();
}

#[cfg(test)]
#[path = "tests/logging/mod.rs"]
mod tests;

#[cfg(target_arch = "wasm32")]
mod web_console {
    use std::io::{self, Write};

    use tracing_subscriber::fmt::MakeWriter;

    pub struct MakeWebConsoleWriter;

    impl<'a> MakeWriter<'a> for MakeWebConsoleWriter {
        type Writer = WebConsoleWriter;

        fn make_writer(&'a self) -> Self::Writer {
            WebConsoleWriter { buf: Vec::new() }
        }
    }

    pub struct WebConsoleWriter {
        buf: Vec<u8>,
    }

    impl Write for WebConsoleWriter {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.buf.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for WebConsoleWriter {
        fn drop(&mut self) {
            if self.buf.is_empty() {
                return;
            }
            while matches!(self.buf.last(), Some(b'\n' | b'\r')) {
                self.buf.pop();
            }
            if self.buf.is_empty() {
                return;
            }
            let message = String::from_utf8_lossy(&self.buf);
            web_sys::console::log_1(&message.as_ref().into());
        }
    }
}

/// Bridges `tracing` formatted output to the Android system log so it is
/// visible through `adb logcat`. Each event is buffered and emitted as a single
/// `__android_log_write` call when the per-event writer is dropped.
#[cfg(target_os = "android")]
mod logcat {
    use std::ffi::{CString, c_char, c_int};
    use std::io::{self, Write};

    use tracing_subscriber::fmt::MakeWriter;

    // ANDROID_LOG_INFO from <android/log.h>.
    const ANDROID_LOG_INFO: c_int = 4;
    const TAG: &[u8] = b"acacia\0";

    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }

    pub struct LogcatWriter {
        buf: Vec<u8>,
    }

    impl Write for LogcatWriter {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.buf.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for LogcatWriter {
        fn drop(&mut self) {
            if self.buf.is_empty() {
                return;
            }
            // logcat appends its own newline; drop trailing line breaks.
            while matches!(self.buf.last(), Some(b'\n' | b'\r')) {
                self.buf.pop();
            }
            // Interior NULs would truncate the C string passed to liblog.
            for byte in &mut self.buf {
                if *byte == 0 {
                    *byte = b' ';
                }
            }
            if let Ok(message) = CString::new(std::mem::take(&mut self.buf)) {
                // SAFETY: `TAG` is NUL-terminated and `message` is a valid
                // NUL-terminated C string; liblog copies both.
                unsafe {
                    __android_log_write(ANDROID_LOG_INFO, TAG.as_ptr() as *const c_char, message.as_ptr());
                }
            }
        }
    }

    pub struct MakeLogcatWriter;

    impl<'a> MakeWriter<'a> for MakeLogcatWriter {
        type Writer = LogcatWriter;

        fn make_writer(&'a self) -> Self::Writer {
            LogcatWriter { buf: Vec::new() }
        }
    }
}
