//! A plugin that tells the test that loaded it what happened, through a service the
//! test offers, because nothing can call the plugin before `load` or after `unload`.
//! It also uses the editor service the way a plugin would, and tries what it must
//! not be able to do.

use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::atomic::{AtomicPtr, Ordering};

use acacia::plugin::{export_plugin, PluginHost, PLUGIN_OK};

/// `ACACIA_EDITOR_SERVICE` from `acacia_plugin.h`. The editor service is a C
/// table a plugin binds from the header, as a C or C++ plugin does; the Rust
/// facade has no editor API, as the editor's typed API is C#.
const EDITOR_SERVICE: &CStr = c"acacia.editor";
const EDITOR_SERVICE_VERSION: u32 = 0;

/// `acacia_editor_event_fn` from `acacia_plugin.h`.
pub type EditorEventFn = unsafe extern "C" fn(event_json: *const c_char, user: *mut c_void);

/// `acacia_editor_command_fn` from `acacia_plugin.h`.
pub type EditorCommandFn = unsafe extern "C" fn(user: *mut c_void);

/// `acacia_editor_service` from `acacia_plugin.h`.
#[repr(C)]
pub struct EditorService {
    pub subscribe: unsafe extern "C" fn(kind: *const c_char, callback: Option<EditorEventFn>, user: *mut c_void) -> i32,
    pub add_command: unsafe extern "C" fn(
        id: *const c_char,
        menu_path: *const c_char,
        run: Option<EditorCommandFn>,
        user: *mut c_void,
    ) -> i32,
    pub call:
        unsafe extern "C" fn(api: *const c_char, arguments_json: *const c_char, out_json: *mut *const c_char) -> i32,
}

/// The test's `acacia.test_probe` service.
#[repr(C)]
pub struct ProbeV1 {
    pub record: extern "C" fn(*const c_char),
    pub report: extern "C" fn(*const c_char),
    pub refuse_load: extern "C" fn() -> bool,
}

static PROBE: AtomicPtr<ProbeV1> = AtomicPtr::new(std::ptr::null_mut());
static EDITOR: AtomicPtr<EditorService> = AtomicPtr::new(std::ptr::null_mut());

const API: &CStr = c"Acacia.Editor.Session.Scripting.ScriptReloadState";

fn report(message: impl Into<String>) {
    let message = CString::new(message.into()).unwrap();
    // SAFETY: `on_load` stores only the `'static` table the test offers.
    if let Some(probe) = unsafe { PROBE.load(Ordering::Relaxed).as_ref() } {
        (probe.report)(message.as_ptr());
    }
}

fn editor() -> &'static EditorService {
    // SAFETY: `on_load` stores only the `'static` table the editor offers as
    // `acacia.editor` service.
    unsafe { EDITOR.load(Ordering::Relaxed).as_ref() }.expect("the editor service")
}

fn call(api: &CStr) -> (i32, String) {
    let mut out = std::ptr::null();
    // SAFETY: `call` is the editor's own function, `api` is NUL-terminated, null
    // asks for no arguments, and `out` is a live local.
    let status = unsafe { (editor().call)(api.as_ptr(), std::ptr::null(), &mut out) };
    // SAFETY: with `out` given, the editor always sets it to its NUL-terminated
    // result, valid until the next `call` on this thread.
    let text = unsafe { CStr::from_ptr(out) }.to_string_lossy().into_owned();
    (status, text)
}

unsafe extern "C" fn on_selection(event_json: *const c_char, user: *mut c_void) {
    // SAFETY: the editor passes the event as NUL-terminated JSON, valid during the
    // call.
    let event = unsafe { CStr::from_ptr(event_json) }.to_string_lossy();
    report(format!("event user={} {event}", user as usize));
}

unsafe extern "C" fn on_ping(user: *mut c_void) {
    report(format!("ping user={}", user as usize));
    let (status, result) = call(API);
    report(format!("call status={status} {result}"));
    let (status, _) = call(c"No.Such.Api");
    report(format!("unknown api status={status}"));
    // SAFETY: `subscribe` is the editor's own function, the kind is a
    // NUL-terminated literal, and the callback matches `EditorEventFn`.
    let late = unsafe {
        (editor().subscribe)(
            c"selectionChanged".as_ptr(),
            Some(on_selection),
            std::ptr::null_mut(),
        )
    };
    report(format!("late subscribe status={late}"));
    let status = std::thread::spawn(|| call(API).0).join().unwrap();
    report(format!("off-thread call status={status}"));
}

fn on_load(host: &PluginHost) -> Result<(), String> {
    // SAFETY: `get_service` is the host's own function, and the name is a
    // NUL-terminated literal.
    let table = unsafe { (host.get_service)(c"acacia.test_probe".as_ptr(), 1) }.cast::<ProbeV1>();
    // SAFETY: the test registers a `'static` `ProbeV1` as `acacia.test_probe`
    // version 1, and the host returns null for anything it does not offer.
    let probe = unsafe { table.as_ref() }.ok_or("the test offers no probe")?;
    if (probe.refuse_load)() {
        return Err("native-editor-plugin refuses to load".to_owned());
    }
    PROBE.store(table.cast_mut(), Ordering::Relaxed);
    // SAFETY: as above, with a NUL-terminated name.
    let table = unsafe { (host.get_service)(EDITOR_SERVICE.as_ptr(), EDITOR_SERVICE_VERSION) }.cast::<EditorService>();
    // SAFETY: the editor offers a `'static` `EditorService` as `acacia.editor`, and the host
    // returns null for anything it does not offer.
    let editor = unsafe { table.as_ref() }.ok_or("the editor offers no service")?;
    EDITOR.store(table.cast_mut(), Ordering::Relaxed);

    let (status, _) = call(API);
    report(format!("call in load status={status}"));
    // SAFETY: `subscribe` is the editor's own function, the kind is a
    // NUL-terminated literal, and the callback matches `EditorEventFn`.
    let unknown = unsafe {
        (editor.subscribe)(
            c"noSuchEvent".as_ptr(),
            Some(on_selection),
            std::ptr::null_mut(),
        )
    };
    report(format!("unknown event status={unknown}"));
    // SAFETY: as above; the editor only hands `user` back to the callback.
    let subscribed = unsafe {
        (editor.subscribe)(
            c"selectionChanged".as_ptr(),
            Some(on_selection),
            5 as *mut c_void,
        )
    };
    assert_eq!(subscribed, PLUGIN_OK);
    // SAFETY: as above; subscribe to worldChanged, hierarchyChanged and undoChanged.
    assert_eq!(
        unsafe { (editor.subscribe)(c"worldChanged".as_ptr(), Some(on_selection), 6 as *mut c_void) },
        PLUGIN_OK
    );
    assert_eq!(
        unsafe { (editor.subscribe)(c"hierarchyChanged".as_ptr(), Some(on_selection), 7 as *mut c_void) },
        PLUGIN_OK
    );
    assert_eq!(
        unsafe { (editor.subscribe)(c"undoChanged".as_ptr(), Some(on_selection), 8 as *mut c_void) },
        PLUGIN_OK
    );
    // SAFETY: `add_command` is the editor's own function, the id and menu path
    // are NUL-terminated literals, and the callback matches `EditorCommandFn`.
    let added = unsafe {
        (editor.add_command)(
            c"fixture.native.ping".as_ptr(),
            c"Fixture/Native Ping".as_ptr(),
            Some(on_ping),
            7 as *mut c_void,
        )
    };
    assert_eq!(added, PLUGIN_OK);
    // SAFETY: as above, with no menu path.
    let again = unsafe {
        (editor.add_command)(
            c"fixture.native.ping".as_ptr(),
            std::ptr::null(),
            Some(on_ping),
            std::ptr::null_mut(),
        )
    };
    report(format!("duplicate command status={again}"));
    (probe.record)(c"load".as_ptr());
    Ok(())
}

fn on_unload() {
    let (status, _) = call(API);
    report(format!("call in unload status={status}"));
    // SAFETY: `on_load` stores only the `'static` table the test offers.
    if let Some(probe) = unsafe { PROBE.load(Ordering::Relaxed).as_ref() } {
        (probe.record)(c"unload".as_ptr());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn native_editor_plugin_value() -> i32 {
    7
}

export_plugin! {
    name: "native_editor_plugin",
    version: "0.1.0",
    exports: &[
        acacia::plugin::PluginExport {
            name: c"native_editor_plugin_value".as_ptr(),
            function: native_editor_plugin_value as *const (),
            signature: c"i32()".as_ptr(),
        },
    ],
    load: on_load,
    unload: on_unload,
}
