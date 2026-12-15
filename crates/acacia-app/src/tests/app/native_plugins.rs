use super::*;
use crate::app::PluginLibraryNotifier;
use core::cell::RefCell;
use std::path::PathBuf;

thread_local! {
    static REGISTRATIONS: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
    static REMOVALS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

unsafe extern "C" fn register(name: *const u8, len: i32, path: *const u8, path_len: i32) {
    // SAFETY: the notifier passes `name` readable for `len` bytes for the
    // duration of the call.
    let name = unsafe { core::slice::from_raw_parts(name, len as usize) };
    let name = core::str::from_utf8(name).unwrap();
    // SAFETY: the notifier passes `path` readable for `path_len` bytes for the
    // duration of the call.
    let path = unsafe { core::slice::from_raw_parts(path, path_len as usize) };
    let path = core::str::from_utf8(path).unwrap();
    REGISTRATIONS.with_borrow_mut(|log| log.push((name.into(), path.into())));
}

unsafe extern "C" fn unregister(name: *const u8, len: i32) {
    // SAFETY: the notifier passes `name` readable for `len` bytes for the
    // duration of the call.
    let name = unsafe { core::slice::from_raw_parts(name, len as usize) };
    let name = core::str::from_utf8(name).unwrap();
    REMOVALS.with_borrow_mut(|log| log.push(name.into()));
}

fn fixture() -> (tempfile::TempDir, PathBuf) {
    let dependency = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../acacia-dylib");
    let source = std::fs::read_to_string(dependency.join("tests/fixtures/error-plugin/src/lib.rs")).unwrap();
    build_plugin(&format!(
        "{source}\n{}",
        r#"
static VALUE: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
#[unsafe(no_mangle)]
pub extern "C" fn fixture_exchange(value: i32) -> i32 {
    VALUE.swap(value, core::sync::atomic::Ordering::Relaxed)
}
"#
    ))
}

fn build_plugin(source: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let dependency = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../acacia-dylib")
        .canonicalize()
        .unwrap();
    let manifest = dir.path().join("Cargo.toml");
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/lib.rs"), source).unwrap();
    std::fs::write(
        &manifest,
        format!(
            "[package]\nname = 'vendor-package'\nversion = '0.1.0'\nedition = '2021'\n\
             [workspace]\n[lib]\nname = 'vendor_math'\ncrate-type = ['cdylib']\n\
             [dependencies]\nacacia-dylib = {{ path = {} }}\n",
            toml::Value::String(dependency.to_str().unwrap().to_owned()),
        ),
    )
    .unwrap();
    let output = std::process::Command::new(env!("CARGO"))
        .args(["build", "--offline", "--manifest-path"])
        .arg(manifest)
        .arg("--target-dir")
        .arg(dir.path().join("target"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let path = dir
        .path()
        .join("target/debug")
        .join(acacia_dylib::dylib_filename("vendor_math"));
    (dir, path)
}

#[test]
fn native_plugin_import_identity_survives_load_unload_and_embedding() {
    let (_directory, path) = fixture();
    let mut app = App::new();
    app.add_resource(PluginLibraryNotifier {
        register: Some(register),
        unregister: Some(unregister),
    });
    let name = app.load_dylib_plugin("math_adapter", &path).unwrap();
    assert_eq!(name, "error_plugin");
    REGISTRATIONS.with_borrow(|log| assert_eq!(log.last().unwrap().0, "math_adapter"));
    let initial_path = REGISTRATIONS.with_borrow(|log| PathBuf::from(&log.last().unwrap().1));
    #[cfg(feature = "hot-reload")]
    assert_ne!(initial_path, path.canonicalize().unwrap());
    assert!(app.load_dylib_plugin("math_adapter", &path).is_err());
    app.unload_native_plugin(&name).unwrap();
    REMOVALS.with_borrow(|log| assert_eq!(log.last().unwrap(), "math_adapter"));
    assert!(initial_path.is_file(), "published image must survive unload");
    let name = app.load_dylib_plugin("math_adapter", &path).unwrap();
    assert_eq!(name, "error_plugin");
    let replacement_path = REGISTRATIONS.with_borrow(|log| PathBuf::from(&log.last().unwrap().1));
    #[cfg(feature = "hot-reload")]
    assert_ne!(replacement_path, path.canonicalize().unwrap());
    #[cfg(feature = "hot-reload")]
    assert_ne!(replacement_path, initial_path);
    assert!(replacement_path.is_file());
    assert!(initial_path.is_file(), "prior image must survive registration");
    app.unload_native_plugin(&name).unwrap();
    #[cfg(feature = "native-plugin-embedded")]
    {
        app.register_embedded_native_plugin("math_adapter");
        REGISTRATIONS.with_borrow(|log| assert_eq!(log.last().unwrap(), &("math_adapter".into(), "@main".into())));
    }
}

#[test]
#[cfg(feature = "hot-reload")]
fn reloaded_plugin_notifier_selects_the_same_stateful_image() {
    use crate::app::DylibRegistry;
    let (_directory, source) = fixture();
    let mut app = App::new();
    app.add_resource(PluginLibraryNotifier {
        register: Some(register),
        unregister: Some(unregister),
    });
    app.load_dylib_plugin("error_api", &source).unwrap();
    let initial_path = REGISTRATIONS.with_borrow(|log| PathBuf::from(&log.last().unwrap().1));
    assert_ne!(initial_path, source.canonicalize().unwrap());
    app.reload_native_plugin("error_plugin", &source).unwrap();
    let first_path = REGISTRATIONS.with_borrow(|log| PathBuf::from(&log.last().unwrap().1));
    assert_ne!(first_path, source.canonicalize().unwrap());
    // SAFETY: `trigger_error` and the `export_plugin!` getter `acacia_plugin_get_last_error` are
    // exported as `extern "C" fn() -> i32` and `extern "C" fn() -> *const u8` (`*const c_char` has
    // the same ABI). `trigger` is called only while the registry still holds that image. `managed`
    // opens `first_path`, the image the registry already mapped, so no initializer runs again and
    // its own reference keeps `getter` and the plugin's thread-local message alive across the
    // second reload. Each `getter()` result is that NUL-terminated thread-local string, which
    // nothing on this thread replaces before `CStr::from_ptr` reads it.
    unsafe {
        let exchange = app
            .world
            .resource::<DylibRegistry>()
            .symbol_value::<extern "C" fn(i32) -> i32>("error_plugin", b"fixture_exchange\0")
            .unwrap()
            .unwrap();
        assert_eq!(exchange(73), 0);
        let managed = acacia_dylib::DynamicLibrary::load(&first_path).unwrap();
        let published = managed
            .symbol_value::<extern "C" fn(i32) -> i32>(b"fixture_exchange\0")
            .unwrap();
        assert_eq!(published(73), 73, "the path must name the same image");
        app.reload_native_plugin("error_plugin", &source).unwrap();
        assert!(
            first_path.is_file(),
            "published generation must survive a subsequent reload"
        );
        assert_eq!(published(73), 73, "the old generation must stay callable");
    }
}

#[test]
fn a_host_connected_after_loading_is_told_about_loaded_plugins() {
    let (_directory, path) = fixture();
    let mut app = App::new();
    let name = app.load_dylib_plugin("late_host", &path).unwrap();
    REGISTRATIONS.with_borrow(|log| assert!(log.is_empty()));

    app.connect_plugin_library_notifier(PluginLibraryNotifier {
        register: Some(register),
        unregister: Some(unregister),
    });

    let registered = REGISTRATIONS.with_borrow(|log| {
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].0, "late_host");
        PathBuf::from(&log[0].1)
    });
    assert!(registered.is_file());

    app.unload_native_plugin(&name).unwrap();
    REMOVALS.with_borrow(|log| assert_eq!(log.last().unwrap(), "late_host"));
    #[cfg(feature = "hot-reload")]
    assert!(
        registered.is_file(),
        "an image managed code may have imported must survive unload"
    );

    // An unloaded plugin is not replayed to a host that connects after it.
    REGISTRATIONS.with_borrow_mut(Vec::clear);
    app.connect_plugin_library_notifier(PluginLibraryNotifier {
        register: Some(register),
        unregister: Some(unregister),
    });
    REGISTRATIONS.with_borrow(|log| assert!(log.is_empty()));
}

#[test]
#[cfg(feature = "native-plugin-embedded")]
fn a_host_connected_after_registration_is_told_about_embedded_plugins() {
    let mut app = App::new();
    app.register_embedded_native_plugin("embedded");
    REGISTRATIONS.with_borrow(|log| assert!(log.is_empty()));

    app.connect_plugin_library_notifier(PluginLibraryNotifier {
        register: Some(register),
        unregister: Some(unregister),
    });

    REGISTRATIONS.with_borrow(|log| {
        assert_eq!(log.as_slice(), &[("embedded".into(), "@main".into())]);
    });
}

#[test]
#[cfg(all(unix, not(feature = "hot-reload")))]
fn managed_plugin_without_reload_loads_from_read_only_directory() {
    use std::os::unix::fs::PermissionsExt;
    let (_directory, path) = fixture();
    let parent = path.parent().unwrap();
    let permissions = std::fs::metadata(parent).unwrap().permissions();
    std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o555)).unwrap();
    let mut app = App::new();
    app.add_resource(PluginLibraryNotifier {
        register: Some(register),
        unregister: Some(unregister),
    });
    let result = app.load_dylib_plugin("read_only", &path);
    std::fs::set_permissions(parent, permissions).unwrap();
    let name = result.unwrap();
    // SAFETY: `fixture_exchange` is exported by the test fixture as
    // `extern "C" fn(i32) -> i32`, and `DylibRegistry` keeps the library
    // loaded until `unload_native_plugin` below.
    let exchange = unsafe {
        app.world
            .resource::<crate::app::DylibRegistry>()
            .symbol_value::<extern "C" fn(i32) -> i32>(&name, b"fixture_exchange\0")
    }
    .unwrap()
    .unwrap();
    assert_eq!(exchange(73), 0);
    app.unload_native_plugin(&name).unwrap();
    app.load_dylib_plugin("read_only", &path).unwrap();
    // SAFETY: `fixture_exchange` is exported by the reloaded test fixture as
    // `extern "C" fn(i32) -> i32`, and `DylibRegistry` keeps the library
    // loaded while `exchange` is called below.
    let exchange = unsafe {
        app.world
            .resource::<crate::app::DylibRegistry>()
            .symbol_value::<extern "C" fn(i32) -> i32>(&name, b"fixture_exchange\0")
    }
    .unwrap()
    .unwrap();
    assert_eq!(
        exchange(0),
        0,
        "explicit unload must release the source image when no managed consumer loaded it"
    );
    REGISTRATIONS.with_borrow(|log| {
        assert_eq!(PathBuf::from(&log.last().unwrap().1), path.canonicalize().unwrap());
    });
}

#[test]
#[cfg(feature = "profiler")]
fn a_plugin_loaded_through_the_app_can_profile() {
    let _guard = crate::profiler_plugin::lock_profiler_for_test(true);
    let (_directory, path) = build_plugin(
        r#"
use acacia_dylib::{export_plugin, PluginHost, ProfilerService, PROFILER_SERVICE, PROFILER_SERVICE_VERSION};

fn on_load(host: &PluginHost) -> Result<(), String> {
    // SAFETY: `get_service` is the host's own function, and the name is a C string.
    let table = unsafe { (host.get_service)(PROFILER_SERVICE.as_ptr(), PROFILER_SERVICE_VERSION) };
    // SAFETY: a host that offers the service offers a `'static` `ProfilerService`.
    let profiler = unsafe { table.cast::<ProfilerService>().as_ref() }.ok_or("no profiler service")?;
    // SAFETY: all callbacks are the host's own functions, and names are C strings.
    unsafe {
        (profiler.begin_scope)(c"plugin_scope".as_ptr());
        (profiler.counter)(c"plugin_counter".as_ptr(), 4);
        (profiler.gauge)(c"plugin_gauge".as_ptr(), 12.5);
        (profiler.end_scope)();
    }
    Ok(())
}

export_plugin! {
    name: "profiled_plugin",
    version: "0.1.0",
    exports: [],
    load: on_load,
}
"#,
    );

    App::new().load_dylib_plugin("profiled", &path).unwrap();

    let samples = acacia_profiler::scope::take_thread_samples();
    assert!(
        samples.spans.iter().any(|span| span.name == "plugin_scope"),
        "the plugin's scope should reach the engine's profiler: {:?}",
        samples.spans
    );
    assert!(samples.counters.contains(&acacia_profiler::CounterRecord {
        name: "plugin_counter".to_string(),
        value: 4,
    }));
    assert!(samples.gauges.contains(&acacia_profiler::GaugeRecord {
        name: "plugin_gauge".to_string(),
        value: 12.5,
    }));
}

#[test]
fn native_plugin_loading_rejects_engine_import_names_before_file_access() {
    let mut app = App::new();
    for name in ["acacia_ffi", "acacia_net", "acacia_http_server"] {
        let result = app.load_dylib_plugin(name, std::path::Path::new("does-not-exist"));
        assert!(matches!(
            result,
            Err(acacia_dylib::DylibError::ReservedImportName { .. })
        ));
    }
}
