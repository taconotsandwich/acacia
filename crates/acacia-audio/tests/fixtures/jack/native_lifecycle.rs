#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix {
    use std::ffi::{CStr, c_char, c_int, c_void};
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    static STOPPING: AtomicBool = AtomicBool::new(false);
    static SHUTDOWN_SEEN: AtomicBool = AtomicBool::new(false);

    unsafe extern "C" fn process(_frames: jack_sys::jack_nframes_t, _data: *mut c_void) -> c_int {
        0
    }

    unsafe extern "C" fn shutdown_notice(_data: *mut c_void) {
        SHUTDOWN_SEEN.store(true, Ordering::SeqCst);
    }

    fn open_probe() {
        let mut status: jack_sys::jack_status_t = 0;
        // SAFETY: the name is NUL-terminated and `status` is writable.
        let client = unsafe {
            jack_sys::jack_client_open(
                c"acacia_native_probe".as_ptr(),
                jack_sys::JackNoStartServer,
                &mut status,
            )
        };
        if !client.is_null() {
            // SAFETY: `client` was returned by `jack_client_open`.
            unsafe { jack_sys::jack_client_close(client) };
        }
    }

    fn version_string() -> String {
        let Ok(library) = jack_sys::library() else {
            return "unknown".to_owned();
        };
        // SAFETY: `jack_get_version_string` is an argument-free function returning a static C string.
        let Ok(symbol) =
            (unsafe { library.get::<unsafe extern "C" fn() -> *const c_char>(b"jack_get_version_string\0") })
        else {
            return "unknown".to_owned();
        };
        // SAFETY: the resolved symbol returns a static NUL-terminated version string or null.
        let pointer = unsafe { symbol() };
        if pointer.is_null() {
            return "unknown".to_owned();
        }
        // SAFETY: `pointer` is non-null and NUL-terminated for the library's lifetime.
        unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned()
    }

    fn restart(control_path: &str) {
        let mut stream = UnixStream::connect(control_path).expect("connect to fixture control socket");
        writeln!(
            stream,
            "{{\"action\":\"restart\",\"downtime_ms\":500,\"pid\":{}}}",
            std::process::id()
        )
        .expect("write restart request");
        stream.flush().expect("flush restart request");
        let mut reply = String::new();
        BufReader::new(stream)
            .read_line(&mut reply)
            .expect("read restart reply");
        assert!(reply.contains("\"ok\": true"), "unexpected control reply: {reply}");
    }

    pub fn run() {
        let Ok(control_path) = std::env::var("ACACIA_AUDIO_TEST_CONTROL") else {
            println!("jack_native_lifecycle: ignored (requires the isolated JACK fixture)");
            return;
        };
        let mode = std::env::args().nth(1).unwrap_or_else(|| "reopen".to_owned());
        assert!(
            matches!(
                mode.as_str(),
                "idle" | "reopen" | "discovery" | "reopen_close_only" | "discovery_close_only"
            ),
            "unknown mode {mode}"
        );
        let discover = mode.contains("discovery");
        let mut status: jack_sys::jack_status_t = 0;
        // SAFETY: the name is NUL-terminated and `status` is writable.
        let client = unsafe {
            jack_sys::jack_client_open(c"acacia_native_held".as_ptr(), jack_sys::JackNoStartServer, &mut status)
        };
        assert!(!client.is_null(), "jack_client_open failed with status {status}");
        // SAFETY: `client` is valid and both callbacks are C-ABI functions that do not panic.
        unsafe {
            jack_sys::jack_on_shutdown(client, Some(shutdown_notice), ptr::null_mut());
            assert_eq!(
                jack_sys::jack_set_process_callback(client, Some(process), ptr::null_mut()),
                0
            );
            assert_eq!(jack_sys::jack_activate(client), 0);
        }
        eprintln!("held client={client:p} mode={mode} libjack={}", version_string());
        let worker = discover.then(|| {
            thread::spawn(|| {
                while !STOPPING.load(Ordering::SeqCst) {
                    open_probe();
                    thread::sleep(Duration::from_millis(1));
                }
            })
        });
        restart(&control_path);
        if let Some(worker) = worker {
            STOPPING.store(true, Ordering::SeqCst);
            worker.join().expect("join discovery thread");
        }
        if mode.contains("reopen") {
            open_probe();
        }
        assert!(SHUTDOWN_SEEN.load(Ordering::SeqCst));
        if !mode.contains("close_only") {
            eprintln!("deactivating held client={client:p}");
            // SAFETY: `client` was opened by this process and has not been closed.
            let result = unsafe { jack_sys::jack_deactivate(client) };
            eprintln!("deactivate returned {result}");
        }
        eprintln!("closing held client={client:p}");
        // SAFETY: `client` was opened by this process and is closed once here.
        let result = unsafe { jack_sys::jack_client_close(client) };
        eprintln!("close returned {result}");
    }
}

fn main() {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    unix::run();
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    println!("jack_native_lifecycle: ignored (requires Linux or macOS)");
}
