use std::{
    ffi::{c_char, c_int, c_uint, c_ulong, c_void},
    ptr::NonNull,
    sync::OnceLock,
};

use libloading::Library;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, WindowHandle, XlibDisplayHandle, XlibWindowHandle,
};

type Display = c_void;
type Window = c_ulong;

struct Xlib {
    _library: Library,
    open_display: unsafe extern "C" fn(*const c_char) -> *mut Display,
    default_root: unsafe extern "C" fn(*mut Display) -> Window,
    create_window: unsafe extern "C" fn(
        *mut Display,
        Window,
        c_int,
        c_int,
        c_uint,
        c_uint,
        c_uint,
        c_ulong,
        c_ulong,
    ) -> Window,
    map_window: unsafe extern "C" fn(*mut Display, Window) -> c_int,
    sync: unsafe extern "C" fn(*mut Display, c_int) -> c_int,
    destroy_window: unsafe extern "C" fn(*mut Display, Window) -> c_int,
    close_display: unsafe extern "C" fn(*mut Display) -> c_int,
}

impl Xlib {
    fn load() -> Result<Self, libloading::Error> {
        // SAFETY: the platform Xlib library and symbols use the declared stable C signatures.
        // Function pointers cannot outlive the library retained in this value.
        unsafe {
            let library = Library::new("libX11.so.6")?;
            let init_threads =
                *library.get::<unsafe extern "C" fn() -> c_int>(b"XInitThreads\0")?;
            assert_ne!(init_threads(), 0, "Xlib supports threaded calls");
            Ok(Self {
                open_display: *library.get(b"XOpenDisplay\0")?,
                default_root: *library.get(b"XDefaultRootWindow\0")?,
                create_window: *library.get(b"XCreateSimpleWindow\0")?,
                map_window: *library.get(b"XMapWindow\0")?,
                sync: *library.get(b"XSync\0")?,
                destroy_window: *library.get(b"XDestroyWindow\0")?,
                close_display: *library.get(b"XCloseDisplay\0")?,
                _library: library,
            })
        }
    }
}

pub(super) struct XWindow {
    xlib: &'static Xlib,
    display: NonNull<Display>,
    window: Window,
}

// SAFETY: `Xlib::load` calls `XInitThreads` before any display is opened, so this display
// connection and its window may be used, and finally closed, from whichever thread owns the
// value; `xlib` is a `'static` function table in a `OnceLock` that is never unloaded.
unsafe impl Send for XWindow {}
// SAFETY: Shared references only hand out the raw display pointer and window id for surface
// creation, and with `XInitThreads` active Xlib locks the display internally for concurrent
// calls. `Drop` needs `&mut self`, so it runs only after every shared borrower, such as the
// surface target's `Arc`, is gone.
unsafe impl Sync for XWindow {}

impl XWindow {
    pub fn open() -> Option<Self> {
        if std::env::var_os("DISPLAY").is_none() {
            return unavailable("DISPLAY is unset; run under Xvfb for live presentation");
        }
        static XLIB: OnceLock<Result<Xlib, libloading::Error>> = OnceLock::new();
        let xlib = match XLIB.get_or_init(Xlib::load) {
            Ok(xlib) => xlib,
            Err(error) => return unavailable(&error.to_string()),
        };
        // SAFETY: Xlib was initialized, null selects DISPLAY, and all returned objects remain
        // owned until this target's Drop after the Vulkan surface releases its retained Arc.
        unsafe {
            let Some(display) = NonNull::new((xlib.open_display)(std::ptr::null())) else {
                return unavailable("XOpenDisplay failed");
            };
            let window = (xlib.create_window)(
                display.as_ptr(),
                (xlib.default_root)(display.as_ptr()),
                0,
                0,
                64,
                48,
                0,
                0,
                0,
            );
            assert_ne!(window, 0, "a real X11 window is created");
            (xlib.map_window)(display.as_ptr(), window);
            (xlib.sync)(display.as_ptr(), 0);
            Some(Self {
                xlib,
                display,
                window,
            })
        }
    }
}

impl HasDisplayHandle for XWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // SAFETY: this display remains open throughout the borrowed handle's lifetime.
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Xlib(XlibDisplayHandle::new(
                Some(self.display),
                0,
            )))
        })
    }
}

impl HasWindowHandle for XWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        // SAFETY: the mapped window remains alive throughout the borrowed handle's lifetime.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Xlib(XlibWindowHandle::new(self.window)))
        })
    }
}

impl Drop for XWindow {
    fn drop(&mut self) {
        // SAFETY: the last target owner releases the window only after Vulkan destroys its
        // surface. These are the live window/display created and owned by this instance.
        unsafe {
            (self.xlib.destroy_window)(self.display.as_ptr(), self.window);
            (self.xlib.close_display)(self.display.as_ptr());
        }
    }
}

fn unavailable<T>(reason: &str) -> Option<T> {
    assert!(
        std::env::var_os("ACACIA_REQUIRE_PRESENT").is_none_or(|value| value != "1"),
        "ACACIA_REQUIRE_PRESENT=1 requires a live X11 surface: {reason}"
    );
    eprintln!("skip: live Vulkan presentation unavailable: {reason}");
    None
}
