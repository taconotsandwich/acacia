#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use acacia_ecs::{Event, IntoSystem, Phase, Resource, Schedule, World};

use crate::plugin::{Plugin, PluginGroup};
use crate::settings::{SettingsProvider, SettingsRegistry};

/// Newtype wrapper to implement Resource for FunctionRegistry.
#[cfg(not(target_arch = "wasm32"))]
pub struct DylibRegistry(pub acacia_dylib::FunctionRegistry);
#[cfg(not(target_arch = "wasm32"))]
impl Resource for DylibRegistry {}

#[cfg(not(target_arch = "wasm32"))]
impl std::ops::Deref for DylibRegistry {
    type Target = acacia_dylib::FunctionRegistry;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl std::ops::DerefMut for DylibRegistry {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Newtype wrapper to implement Resource for LibWatcher.
#[cfg(not(target_arch = "wasm32"))]
pub struct DylibWatcher(pub acacia_dylib::LibWatcher);
#[cfg(not(target_arch = "wasm32"))]
impl Resource for DylibWatcher {}

/// C-ABI hook invoked when a native plugin library is registered.
///
/// Arguments are `(name_ptr, name_len, path_ptr, path_len)` as raw UTF-8 byte
/// slices. The managed callee copies the bytes during the call, so the pointers
/// only need to remain valid for the duration of the call.
///
/// Structurally identical to `acacia-scripting`'s `RegisterPluginLibraryFn` so
/// the runtime can assign the scripting host's pointer directly without a cast.
pub type PluginRegisterFn = unsafe extern "C" fn(*const u8, i32, *const u8, i32);

/// C-ABI hook invoked when a native plugin library is unregistered.
///
/// Arguments are `(name_ptr, name_len)` as a raw UTF-8 byte slice. Structurally
/// identical to `acacia-scripting`'s `UnregisterPluginLibraryFn`.
pub type PluginUnregisterFn = unsafe extern "C" fn(*const u8, i32);

/// Seam connecting native dylib (un)loading to the scripting host's DllImport
/// resolver. `acacia-app` does not depend on `acacia-scripting`, so the hooks
/// are stored as plain C-ABI function pointers. The runtime (which depends on
/// both crates) wires the scripting host's pointers into this resource.
#[derive(Default)]
pub struct PluginLibraryNotifier {
    pub register: Option<PluginRegisterFn>,
    pub unregister: Option<PluginUnregisterFn>,
}
impl Resource for PluginLibraryNotifier {}

/// The root engine object. Owns the World and Schedule, provides a builder
/// API for adding plugins, systems, resources, and events.
pub struct App {
    pub world: World,
    pub schedule: Schedule,
}

impl App {
    pub fn new() -> Self {
        Self {
            world: World::new(),
            schedule: Schedule::new(),
        }
    }

    pub fn add_plugin<P: Plugin>(&mut self, plugin: P) -> &mut Self {
        plugin.build(self);
        self
    }

    pub fn add_plugins<G: PluginGroup>(&mut self, group: G) -> &mut Self {
        group.build(self);
        self
    }

    pub fn add_system<Params>(
        &mut self,
        phase: Phase,
        system: impl IntoSystem<Params, System: 'static>,
    ) -> &mut Self {
        self.schedule.add_system(phase, system);
        self
    }

    pub fn add_exclusive_system(
        &mut self,
        phase: Phase,
        system: impl FnMut(&mut World) + Send + 'static,
    ) -> &mut Self {
        self.schedule.add_exclusive_system(phase, system);
        self
    }

    pub fn add_exclusive_system_to_set(
        &mut self,
        phase: Phase,
        set: &str,
        system: impl FnMut(&mut World) + Send + 'static,
    ) -> &mut Self {
        self.schedule
            .add_exclusive_system_to_set(phase, set, system);
        self
    }

    pub fn add_resource<R: Resource>(&mut self, resource: R) -> &mut Self {
        self.world.insert_resource(resource);
        self
    }

    pub fn add_event<E: Event>(&mut self) -> &mut Self {
        self.world.register_event::<E>();
        self
    }

    /// Register a settings provider type. Inserts `T::default()` as a resource
    /// (if not already present) and adds a `SettingsDescriptor` to the registry
    /// so the settings pipeline can load/save this type.
    pub fn register_settings<T: SettingsProvider>(&mut self) -> &mut Self {
        if self.world.get_resource::<SettingsRegistry>().is_none() {
            self.world.insert_resource(SettingsRegistry::new());
        }
        if self.world.get_resource::<T>().is_none() {
            let config = T::default();
            config.apply_to_world(&mut self.world);
            self.world.insert_resource(config);
        }
        let registry = self.world.resource_mut::<SettingsRegistry>();
        if registry.get(T::KEY).is_none() {
            registry.register::<T>();
        }
        self
    }

    /// Load a native plugin dylib and register it in the FunctionRegistry.
    ///
    /// The shared library must export an `_acacia_manifest` symbol.
    /// Returns the library name on success.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_dylib_plugin(&mut self, path: &Path) -> Result<String, acacia_dylib::DylibError> {
        if self.world.get_resource::<DylibRegistry>().is_none() {
            self.world
                .insert_resource(DylibRegistry(acacia_dylib::FunctionRegistry::new()));
        }
        let name = {
            let registry = self.world.resource_mut::<DylibRegistry>();
            registry.load(path)?.name.clone()
        };
        self.notify_plugin_registered(&name, path);
        Ok(name)
    }

    /// Unload a native plugin dylib by name and notify the scripting host so it
    /// stops resolving symbols against it before the handle is closed.
    ///
    /// No-op (returns `Ok`) if no `DylibRegistry` resource is present.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn unload_native_plugin(&mut self, name: &str) -> Result<(), acacia_dylib::DylibError> {
        self.notify_plugin_unregistered(name);
        if self.world.get_resource::<DylibRegistry>().is_none() {
            return Ok(());
        }
        let registry = self.world.resource_mut::<DylibRegistry>();
        registry.unload(name)
    }

    /// Notify the scripting host that a plugin library is now resolvable at
    /// `path`, passing the canonicalized absolute path so the C# DllImport
    /// resolver can locate it. No-op if no notifier/hook is registered.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn notify_plugin_registered(&self, name: &str, path: &Path) {
        let Some(notifier) = self.world.get_resource::<PluginLibraryNotifier>() else {
            return;
        };
        let Some(register) = notifier.register else {
            return;
        };
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let abs_str = abs.to_string_lossy();
        // SAFETY: `register` is a valid C-ABI hook supplied by the runtime. The
        // managed callee copies the UTF-8 bytes during the call, so the `name`
        // and `abs_str` pointers remain valid for the entire call.
        unsafe {
            register(
                name.as_ptr(),
                name.len() as i32,
                abs_str.as_ptr(),
                abs_str.len() as i32,
            );
        }
    }

    /// Register a RELEASE static-linked native plugin with the scripting host.
    ///
    /// In release builds the CLI compiles each native plugin as a `staticlib`
    /// and force-links it into the host executable, so there is no dylib to
    /// load or canonicalize. Instead we register the plugin under the `@main`
    /// sentinel path: the C# DllImport resolver maps that to
    /// `NativeLibrary.GetMainProgramHandle()`, resolving the plugin's symbols
    /// straight out of the host process. No-op if no notifier/hook is
    /// registered.
    pub fn register_static_native_plugin(&self, name: &str) {
        let Some(notifier) = self.world.get_resource::<PluginLibraryNotifier>() else {
            return;
        };
        let Some(register) = notifier.register else {
            return;
        };
        let path = "@main";
        // SAFETY: `register` is a valid C-ABI hook supplied by the runtime. The
        // managed callee copies the UTF-8 bytes during the call, so the `name`
        // and `path` pointers remain valid for the entire call.
        unsafe {
            register(
                name.as_ptr(),
                name.len() as i32,
                path.as_ptr(),
                path.len() as i32,
            );
        }
    }

    /// Notify the scripting host that a plugin library is no longer resolvable.
    /// No-op if no notifier/hook is registered.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn notify_plugin_unregistered(&self, name: &str) {
        let Some(notifier) = self.world.get_resource::<PluginLibraryNotifier>() else {
            return;
        };
        let Some(unregister) = notifier.unregister else {
            return;
        };
        // SAFETY: `unregister` is a valid C-ABI hook supplied by the runtime.
        // The managed callee copies the UTF-8 bytes during the call, so the
        // `name` pointer remains valid for the entire call.
        unsafe {
            unregister(name.as_ptr(), name.len() as i32);
        }
    }

    /// Scan `[native_plugins]` entries from a project config and load each
    /// plugin dylib. `project_root` is the directory containing `acacia.toml`.
    ///
    /// Each entry is expected to have a `path` field relative to `project_root`
    /// pointing at a crate directory whose compiled dylib is located in
    /// `<path>/target/<profile>/`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn discover_native_plugins(
        &mut self,
        plugins: &std::collections::HashMap<String, acacia_dylib::abi::NativePluginEntry>,
        project_root: &Path,
        profile: &str,
    ) {
        for (name, entry) in plugins {
            let crate_dir = project_root.join(&entry.path);
            let dylib_path = acacia_dylib::dylib_output_path(&crate_dir, name, profile);
            if dylib_path.exists() {
                match self.load_dylib_plugin(&dylib_path) {
                    Ok(lib_name) => {
                        tracing::info!("Loaded native plugin '{}' from {:?}", lib_name, dylib_path);
                    }
                    Err(e) => {
                        tracing::warn!(
                            "Failed to load native plugin '{}' from {:?}: {}",
                            name,
                            dylib_path,
                            e
                        );
                    }
                }
            } else {
                tracing::warn!(
                    "Native plugin '{}' dylib not found at {:?}",
                    name,
                    dylib_path
                );
            }
        }
    }

    /// Poll for library hot-reload events and reload changed plugins.
    ///
    /// This reloads the dylib on the Rust side -- engine code immediately sees
    /// the new plugin through `FunctionRegistry`'s refreshed pointers -- and
    /// re-registers the new path with the C# DllImport resolver. C# scripts that
    /// already P/Invoked the plugin do NOT observe the new code, however: .NET
    /// caches a `[DllImport]` handle per library name for the process lifetime,
    /// and the production NativeAOT host has no unloadable `AssemblyLoadContext`.
    /// So managed code picks up reloaded plugin code only after a managed reload
    /// (play-mode restart / editor domain reload) -- the same constraint Unity
    /// has for native plugins. The editor/CoreCLR path could close this gap via
    /// its collectible-ALC reload infrastructure (GameplayAssemblyLoader /
    /// ReloadBridge) by wiring the CoreCLR plugin notifier and triggering a full
    /// ALC reload here; left for when the editor runtime lands.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn process_lib_reloads(&mut self) {
        let Some(watcher) = self.world.get_resource_mut::<DylibWatcher>() else {
            return;
        };
        let events = watcher.0.poll();
        if events.is_empty() {
            return;
        }
        let registry = match self.world.get_resource_mut::<DylibRegistry>() {
            Some(r) => &mut r.0 as *mut acacia_dylib::FunctionRegistry,
            None => return,
        };
        let mut reloaded: Vec<(String, std::path::PathBuf)> = Vec::new();
        for event in events {
            // SAFETY: DylibWatcher and DylibRegistry are disjoint resources.
            let reg = unsafe { &mut *registry };
            match reg.reload(&event.name, &event.path) {
                Ok(meta) => {
                    tracing::info!(
                        "Hot-reloaded native plugin '{}' v{}",
                        meta.name,
                        meta.version
                    );
                    reloaded.push((meta.name.clone(), event.path.clone()));
                }
                Err(e) => {
                    tracing::warn!("Failed to hot-reload '{}': {}", event.name, e);
                }
            }
        }
        // Notify outside the raw-pointer/registry-borrow region to avoid
        // conflicting borrows of `self`.
        for (name, path) in reloaded {
            self.notify_plugin_registered(&name, &path);
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn process_lib_reloads(&mut self) {}

    /// Run one frame: initialize (if needed) + execute schedule.
    pub fn update(&mut self) {
        self.process_lib_reloads();
        self.schedule.run_once(&mut self.world);
    }

    /// Run one frame like [`update`](Self::update), but catch a panic from any
    /// system (e.g. a panicking script) so a host loop can recover instead of
    /// aborting the process. On a caught panic the world is left as the unwind
    /// left it; callers should stop driving this `App` (play mode: exit the
    /// session; viewport: skip the frame) rather than assume a clean state.
    /// The scripting layer's `DeferredDispatchGuard` already drains its command
    /// queues during the unwind, so the deferred-command state stays consistent.
    pub fn update_guarded(&mut self) -> Result<(), TickPanic> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.update())).map_err(
            |payload| TickPanic {
                message: panic_message(payload),
            },
        )
    }

    /// Initialize the schedule and run exactly one frame.
    ///
    /// Windowed/editor runtimes should drive their own loop and call
    /// `update()` for subsequent frames.
    pub fn run_once(&mut self) {
        self.schedule.initialize(&mut self.world);
        self.update();
    }

    /// Compatibility alias for `run_once()`.
    ///
    /// This does not enter a long-running loop. The real game loop is driven
    /// by the window/editor runtime.
    pub fn run(&mut self) {
        self.run_once();
    }

    /// Build a `Schedule` by temporarily wrapping an existing `World` in an
    /// `App`, running a setup closure that adds plugins/systems, then
    /// extracting just the schedule. The world is returned to the caller
    /// with all plugin-registered resources and components intact.
    ///
    /// This is useful for building a play-mode schedule from gameplay plugins
    /// without constructing a new world.
    pub fn build_schedule(world: &mut World, setup: impl FnOnce(&mut App)) -> Schedule {
        let taken = std::mem::replace(world, World::new());
        let mut app = App {
            world: taken,
            schedule: Schedule::new(),
        };
        setup(&mut app);
        *world = app.world;
        app.schedule
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// Error returned by [`App::update_guarded`] when a system panicked during the
/// tick. Carries the panic payload's message for logging.
#[derive(Debug, Clone)]
pub struct TickPanic {
    pub message: String,
}

impl std::fmt::Display for TickPanic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "engine tick panicked: {}", self.message)
    }
}

impl std::error::Error for TickPanic {}

/// Best-effort extraction of a human-readable message from a panic payload.
/// Rust's `panic!`/`unwrap`/`expect` produce `&'static str` or `String`
/// payloads; anything else falls back to a fixed label.
fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = payload.downcast_ref::<&'static str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic with non-string payload".to_string()
    }
}

#[cfg(test)]
mod tests {
    use acacia_ecs::{system::param::ResMut, Event, Phase, Resource};

    use super::*;
    use crate::plugin::{Plugin, PluginGroup};

    struct Counter {
        value: u32,
    }
    impl Resource for Counter {}

    struct MyEvent;
    impl Event for MyEvent {}

    #[test]
    fn app_new_is_valid() {
        let app = App::new();
        assert_eq!(app.world.alive_count(), 0);
    }

    #[test]
    fn add_resource_accessible() {
        let mut app = App::new();
        app.add_resource(Counter { value: 42 });
        assert_eq!(app.world.resource::<Counter>().value, 42);
    }

    #[test]
    fn add_system_and_update() {
        fn increment(mut counter: ResMut<Counter>) {
            counter.value += 1;
        }

        let mut app = App::new();
        app.add_resource(Counter { value: 0 });
        app.add_system(Phase::Update, increment);
        app.update();

        assert_eq!(app.world.resource::<Counter>().value, 1);
    }

    #[test]
    fn update_guarded_catches_panic_without_aborting() {
        fn boom(_c: ResMut<Counter>) {
            panic!("kaboom in a system");
        }

        let mut app = App::new();
        app.add_resource(Counter { value: 0 });
        app.add_system(Phase::Update, boom);

        // First tick: the panic is caught and its message surfaced.
        let err = app
            .update_guarded()
            .expect_err("a panicking system must yield Err");
        assert!(err.message.contains("kaboom"), "got: {}", err.message);

        // The guard keeps catching on subsequent ticks instead of aborting the
        // process (the same `boom` system panics again).
        assert!(app.update_guarded().is_err());
    }

    #[test]
    fn update_guarded_returns_ok_for_clean_tick() {
        fn increment(mut c: ResMut<Counter>) {
            c.value += 1;
        }

        let mut app = App::new();
        app.add_resource(Counter { value: 0 });
        app.add_system(Phase::Update, increment);
        app.update_guarded().expect("a clean tick returns Ok");
        assert_eq!(app.world.resource::<Counter>().value, 1);
    }

    #[test]
    fn add_plugin_calls_build() {
        struct MyPlugin;
        impl Plugin for MyPlugin {
            fn build(&self, app: &mut App) {
                app.add_resource(Counter { value: 99 });
            }
        }

        let mut app = App::new();
        app.add_plugin(MyPlugin);
        assert_eq!(app.world.resource::<Counter>().value, 99);
    }

    #[test]
    fn add_plugins_group() {
        struct MyGroup;
        impl PluginGroup for MyGroup {
            fn build(self, app: &mut App) {
                app.add_resource(Counter { value: 55 });
            }
        }

        let mut app = App::new();
        app.add_plugins(MyGroup);
        assert_eq!(app.world.resource::<Counter>().value, 55);
    }

    #[test]
    fn update_runs_one_frame() {
        fn sys(mut c: ResMut<Counter>) {
            c.value += 1;
        }

        let mut app = App::new();
        app.add_resource(Counter { value: 0 });
        app.add_system(Phase::Update, sys);

        app.update();
        assert_eq!(app.world.resource::<Counter>().value, 1);

        app.update();
        assert_eq!(app.world.resource::<Counter>().value, 2);
    }

    #[test]
    fn plugin_composability() {
        struct PluginA;
        impl Plugin for PluginA {
            fn build(&self, app: &mut App) {
                app.add_resource(Counter { value: 10 });
            }
        }

        struct PluginB;
        impl Plugin for PluginB {
            fn build(&self, app: &mut App) {
                fn double(mut c: ResMut<Counter>) {
                    c.value *= 2;
                }
                app.add_system(Phase::Update, double);
            }
        }

        let mut app = App::new();
        app.add_plugin(PluginA);
        app.add_plugin(PluginB);
        app.update();

        assert_eq!(app.world.resource::<Counter>().value, 20);
    }

    #[test]
    fn run_initializes_and_updates() {
        fn sys(mut c: ResMut<Counter>) {
            c.value += 1;
        }

        let mut app = App::new();
        app.add_resource(Counter { value: 0 });
        app.add_system(Phase::Update, sys);
        app.run();

        assert_eq!(app.world.resource::<Counter>().value, 1);
    }

    #[test]
    fn run_once_initializes_and_updates_one_frame() {
        fn sys(mut c: ResMut<Counter>) {
            c.value += 1;
        }

        let mut app = App::new();
        app.add_resource(Counter { value: 0 });
        app.add_system(Phase::Update, sys);
        app.run_once();

        assert_eq!(app.world.resource::<Counter>().value, 1);
    }

    #[test]
    fn add_event_registers_event() {
        let mut app = App::new();
        app.add_event::<MyEvent>();
        app.world.send_event(MyEvent);
        let events = app.world.read_events::<MyEvent>();
        assert!(events.is_some());
    }

    #[test]
    fn build_schedule_preserves_world() {
        let mut world = World::new();
        world.insert_resource(Counter { value: 10 });

        fn double(mut c: ResMut<Counter>) {
            c.value *= 2;
        }

        let mut schedule = App::build_schedule(&mut world, |app| {
            app.add_system(Phase::Update, double);
        });

        // World still has the resource
        assert_eq!(world.resource::<Counter>().value, 10);

        // Schedule runs against the world
        schedule.run_once(&mut world);
        assert_eq!(world.resource::<Counter>().value, 20);
    }

    mod plugin_notifier {
        use std::path::Path;
        use std::sync::Mutex;

        use super::super::{App, PluginLibraryNotifier};

        static REGISTER_LOG: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
        static UNREGISTER_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

        // SAFETY: caller passes valid UTF-8 byte slices whose pointers live for
        // the duration of the call (matches the real notifier contract).
        unsafe extern "C" fn mock_register(
            name_ptr: *const u8,
            name_len: i32,
            path_ptr: *const u8,
            path_len: i32,
        ) {
            let name = std::str::from_utf8(std::slice::from_raw_parts(name_ptr, name_len as usize))
                .unwrap()
                .to_string();
            let path = std::str::from_utf8(std::slice::from_raw_parts(path_ptr, path_len as usize))
                .unwrap()
                .to_string();
            REGISTER_LOG.lock().unwrap().push((name, path));
        }

        // SAFETY: see `mock_register`.
        unsafe extern "C" fn mock_unregister(name_ptr: *const u8, name_len: i32) {
            let name = std::str::from_utf8(std::slice::from_raw_parts(name_ptr, name_len as usize))
                .unwrap()
                .to_string();
            UNREGISTER_LOG.lock().unwrap().push(name);
        }

        #[test]
        fn notify_registered_marshals_name_and_path() {
            REGISTER_LOG.lock().unwrap().clear();

            let mut app = App::new();
            app.add_resource(PluginLibraryNotifier {
                register: Some(mock_register),
                unregister: Some(mock_unregister),
            });

            app.notify_plugin_registered("pathfinding", Path::new("/tmp/x"));

            let log = REGISTER_LOG.lock().unwrap();
            assert_eq!(log.len(), 1);
            assert_eq!(log[0].0, "pathfinding");
            // canonicalize of a nonexistent path falls back to the input.
            assert!(
                log[0].1.ends_with("/tmp/x"),
                "expected path to end with input, got {:?}",
                log[0].1
            );
        }

        #[test]
        fn notify_unregistered_marshals_name() {
            UNREGISTER_LOG.lock().unwrap().clear();

            let mut app = App::new();
            app.add_resource(PluginLibraryNotifier {
                register: Some(mock_register),
                unregister: Some(mock_unregister),
            });

            app.notify_plugin_unregistered("pathfinding");

            let log = UNREGISTER_LOG.lock().unwrap();
            assert_eq!(log.len(), 1);
            assert_eq!(log[0], "pathfinding");
        }

        #[test]
        fn notify_is_noop_without_resource() {
            let app = App::new();
            // Must not panic when no PluginLibraryNotifier resource is present.
            app.notify_plugin_registered("x", Path::new("/tmp/y"));
            app.notify_plugin_unregistered("x");
        }

        #[test]
        fn notify_is_noop_with_none_hooks() {
            let mut app = App::new();
            app.add_resource(PluginLibraryNotifier {
                register: None,
                unregister: None,
            });
            // Must not panic when hooks are None.
            app.notify_plugin_registered("x", Path::new("/tmp/y"));
            app.notify_plugin_unregistered("x");
        }
    }
}
