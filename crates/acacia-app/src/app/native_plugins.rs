#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
use alloc::string::String;
#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
use std::path::Path;

use acacia_ecs::Resource;

use super::App;

#[cfg(all(
    not(target_arch = "wasm32"),
    any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"),
    feature = "profiler"
))]
mod profiler_service {
    use core::ffi::{CStr, c_char};

    use acacia_dylib::ProfilerService;

    static PROFILER: ProfilerService = ProfilerService {
        begin_scope,
        end_scope,
        counter,
        gauge,
    };

    /// # Safety
    /// `name` must be null or a valid NUL-terminated string.
    unsafe extern "C" fn begin_scope(name: *const c_char) {
        if name.is_null() {
            acacia_profiler::begin("native plugin");
        } else {
            // SAFETY: `name` is non-null, and this function's `# Safety` section
            // requires it to be NUL-terminated; it is copied before this returns.
            acacia_profiler::begin(&unsafe { CStr::from_ptr(name) }.to_string_lossy());
        }
    }

    unsafe extern "C" fn end_scope() {
        acacia_profiler::end();
    }

    /// # Safety
    /// `name` must be null or a valid NUL-terminated string.
    unsafe extern "C" fn counter(name: *const c_char, delta: i64) {
        if name.is_null() || !acacia_profiler::scope::is_enabled() {
            return;
        }
        // SAFETY: `name` is non-null, and this function's `# Safety` section
        // requires it to be NUL-terminated; it is copied before this returns.
        let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
        if !name.trim().is_empty() {
            acacia_profiler::counter(&name, delta);
        }
    }

    /// # Safety
    /// `name` must be null or a valid NUL-terminated string.
    unsafe extern "C" fn gauge(name: *const c_char, value: f64) {
        if name.is_null() || !acacia_profiler::scope::is_enabled() {
            return;
        }
        // SAFETY: `name` is non-null, and this function's `# Safety` section
        // requires it to be NUL-terminated; it is copied before this returns.
        let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
        if !name.trim().is_empty() {
            acacia_profiler::gauge(&name, value);
        }
    }

    pub(super) fn offer() {
        acacia_dylib::register_service(
            acacia_dylib::PROFILER_SERVICE,
            acacia_dylib::PROFILER_SERVICE_VERSION,
            &PROFILER,
        );
    }
}

/// Newtype wrapper to implement Resource for FunctionRegistry.
#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
pub struct DylibRegistry(pub acacia_dylib::FunctionRegistry);
#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
impl Resource for DylibRegistry {}

#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
#[derive(Default)]
struct PluginLibraries {
    names: std::collections::HashMap<String, String>,
    // Once a scripting host is connected, keep published paths resident through app
    // teardown, including concurrent managed resolution and imports cached against
    // previous generations.
    #[cfg(feature = "hot-reload")]
    images: alloc::vec::Vec<alloc::sync::Arc<acacia_dylib::LoadedLibrary>>,
}
#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
impl Resource for PluginLibraries {}

#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
impl core::ops::Deref for DylibRegistry {
    type Target = acacia_dylib::FunctionRegistry;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
impl core::ops::DerefMut for DylibRegistry {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Newtype wrapper to implement Resource for LibWatcher.
#[cfg(all(not(target_arch = "wasm32"), feature = "hot-reload"))]
pub struct DylibWatcher(pub acacia_dylib::LibWatcher);
#[cfg(all(not(target_arch = "wasm32"), feature = "hot-reload"))]
impl Resource for DylibWatcher {}

/// C-ABI hook invoked when a native plugin library is registered.
///
/// Arguments are `(name_ptr, name_len, path_ptr, path_len)` as raw UTF-8 byte
/// slices. The managed callee copies the bytes during the call, so the pointers
/// only need to remain valid for the duration of the call.
///
/// Structurally identical to `acacia-script-cs`'s `RegisterPluginLibraryFn` so
/// the runtime can assign the scripting host's pointer directly without a cast.
pub type PluginRegisterFn = unsafe extern "C" fn(*const u8, i32, *const u8, i32);

/// C-ABI hook invoked when a native plugin library is unregistered.
///
/// Arguments are `(name_ptr, name_len)` as a raw UTF-8 byte slice. Structurally
/// identical to `acacia-script-cs`'s `UnregisterPluginLibraryFn`.
pub type PluginUnregisterFn = unsafe extern "C" fn(*const u8, i32);

/// Seam connecting native dylib (un)loading to the scripting host's DllImport
/// resolver. `acacia-app` does not depend on `acacia-script-cs`, so the hooks
/// are stored as plain C-ABI function pointers. The runtime (which depends on
/// both crates) connects the scripting host's pointers through
/// [`App::connect_plugin_library_notifier`].
#[derive(Default)]
pub struct PluginLibraryNotifier {
    pub register: Option<PluginRegisterFn>,
    pub unregister: Option<PluginUnregisterFn>,
}
impl Resource for PluginLibraryNotifier {}

/// What each plugin's managed import resolves to, kept for a scripting host that
/// connects after the plugins loaded.
#[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
#[derive(Default)]
struct PluginImportPaths(alloc::collections::BTreeMap<alloc::string::String, alloc::string::String>);
#[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
impl Resource for PluginImportPaths {}

/// Keeps the plugins linked into this executable loaded for the app's lifetime.
#[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
struct LinkedNativePlugins(#[allow(dead_code)] acacia_dylib::linked::LinkedPlugins);
#[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
impl Resource for LinkedNativePlugins {}

impl App {
    /// Connect the scripting host's resolver, telling it about every plugin already
    /// loaded. Plugins load first so that they are ready before any managed code
    /// runs, so this has to happen before that code can import one.
    #[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
    pub fn connect_plugin_library_notifier(&mut self, notifier: PluginLibraryNotifier) {
        if let Some(register) = notifier.register
            && let Some(paths) = self.world.get_resource::<PluginImportPaths>()
        {
            for (name, path) in &paths.0 {
                // SAFETY: `register` is a valid C-ABI hook supplied by the
                // runtime, and the managed callee copies the bytes during the call.
                unsafe {
                    register(name.as_ptr(), name.len() as i32, path.as_ptr(), path.len() as i32);
                }
            }
        }
        #[cfg(all(not(target_arch = "wasm32"), feature = "hot-reload"))]
        if notifier.register.is_some() {
            self.retain_published_images();
        }
        self.world.insert_resource(notifier);
    }

    /// Managed code may now import every plugin loaded so far, and keeps calling a
    /// generation it imported, so each of those images has to stay resident.
    #[cfg(all(not(target_arch = "wasm32"), feature = "hot-reload"))]
    fn retain_published_images(&mut self) {
        let images = match (
            self.world.get_resource::<PluginLibraries>(),
            self.world.get_resource::<DylibRegistry>(),
        ) {
            (Some(plugins), Some(registry)) => plugins
                .names
                .keys()
                .filter_map(|name| registry.library(name))
                .collect::<alloc::vec::Vec<_>>(),
            _ => return,
        };
        self.world.resource_mut::<PluginLibraries>().images.extend(images);
    }

    /// Whether a connected scripting host can import plugins.
    #[cfg(all(not(target_arch = "wasm32"), feature = "hot-reload"))]
    fn scripting_host_connected(&self) -> bool {
        self.world
            .get_resource::<PluginLibraryNotifier>()
            .is_some_and(|notifier| notifier.register.is_some())
    }

    /// Load a native plugin dylib and register it in the FunctionRegistry.
    ///
    /// The shared library must export the plugin entry symbol named after it.
    /// Returns the library name on success.
    ///
    /// Loading runs the library's initializers in this process. This is the
    /// engine's entry point for the project's own native plugins, which it
    /// trusts as it trusts the project's scripts; pass no other library.
    #[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
    pub fn load_dylib_plugin(&mut self, import_name: &str, path: &Path) -> Result<String, acacia_dylib::DylibError> {
        if acacia_dylib::is_engine_import_name(import_name) {
            return Err(acacia_dylib::DylibError::ReservedImportName {
                name: import_name.into(),
            });
        }
        #[cfg(feature = "profiler")]
        profiler_service::offer();
        if self.world.get_resource::<PluginLibraries>().is_none() {
            self.world.insert_resource(PluginLibraries::default());
        }
        if self
            .world
            .resource::<PluginLibraries>()
            .names
            .values()
            .any(|name| name == import_name)
        {
            return Err(acacia_dylib::DylibError::DuplicateName {
                name: import_name.into(),
            });
        }
        if self.world.get_resource::<DylibRegistry>().is_none() {
            self.world
                .insert_resource(DylibRegistry(acacia_dylib::FunctionRegistry::new()));
        }
        let mut registry = self.world.resource_mut::<DylibRegistry>();
        // A scripting host that connects later may import this image for good, so
        // load a generation that leaves the source free for the next build.
        // SAFETY: `path` is one of the project's native plugins, which this
        // entry point loads as trusted code by contract (see the doc above), so
        // its initializers and manifest function are the project's to vouch
        // for.
        #[cfg(feature = "hot-reload")]
        let image = unsafe { registry.load_generation(path) }?;
        // SAFETY: as above, `path` is a trusted project plugin.
        #[cfg(not(feature = "hot-reload"))]
        let image = unsafe { registry.load(path) }?;
        let name = image.metadata().name.clone();
        self.world
            .resource_mut::<PluginLibraries>()
            .names
            .insert(name.clone(), import_name.into());
        #[cfg(feature = "hot-reload")]
        if self.scripting_host_connected() {
            self.world
                .resource_mut::<PluginLibraries>()
                .images
                .push(alloc::sync::Arc::clone(&image));
        }
        self.notify_plugin_registered(import_name, image.loaded_image_path());
        Ok(name)
    }

    /// Unload a native plugin dylib by name and notify the scripting host so it
    /// stops resolving symbols against it before the handle is closed.
    ///
    /// No-op (returns `Ok`) if no `DylibRegistry` resource is present.
    #[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
    pub fn unload_native_plugin(&mut self, name: &str) -> Result<(), acacia_dylib::DylibError> {
        if self.world.get_resource::<DylibRegistry>().is_none() {
            return Ok(());
        }
        let import_name = self
            .world
            .get_resource::<PluginLibraries>()
            .and_then(|names| names.names.get(name).cloned());
        if let Some(import_name) = import_name {
            self.notify_plugin_unregistered(&import_name);
            self.world.resource_mut::<PluginLibraries>().names.remove(name);
        }
        let mut registry = self.world.resource_mut::<DylibRegistry>();
        registry.unload(name)
    }

    /// Record what a plugin's managed import resolves to, and tell the scripting
    /// host if one is connected.
    #[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
    fn publish_plugin_path(&mut self, name: &str, path: &str) {
        if self.world.get_resource::<PluginImportPaths>().is_none() {
            self.world.insert_resource(PluginImportPaths::default());
        }
        self.world
            .resource_mut::<PluginImportPaths>()
            .0
            .insert(name.into(), path.into());
        let Some(notifier) = self.world.get_resource::<PluginLibraryNotifier>() else {
            return;
        };
        let Some(register) = notifier.register else {
            return;
        };
        // SAFETY: `register` is a valid C-ABI hook supplied by the runtime. The
        // managed callee copies the UTF-8 bytes during the call, so the `name`
        // and `path` pointers remain valid for the entire call.
        unsafe {
            register(name.as_ptr(), name.len() as i32, path.as_ptr(), path.len() as i32);
        }
    }

    /// Publish that a plugin library is now resolvable at `path`, passing the
    /// canonicalized absolute path so the C# DllImport resolver can locate it.
    #[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
    pub(crate) fn notify_plugin_registered(&mut self, name: &str, path: &Path) {
        let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        self.publish_plugin_path(name, &abs.to_string_lossy());
    }

    /// Register a native plugin linked into this executable.
    ///
    /// There is no dylib to load or canonicalize. Instead the plugin is
    /// published under the `@main` sentinel path, which the C# resolver maps to
    /// `NativeLibrary.GetMainProgramHandle()`, resolving the plugin's symbols
    /// straight out of the host process.
    #[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
    pub fn register_embedded_native_plugin(&mut self, name: &str) {
        self.publish_plugin_path(name, "@main");
    }

    /// Run `load` for every plugin linked into this executable, and register the
    /// project keys of the crates that linked them. A key's crate may declare only
    /// scripts, so it need not have a plugin to load.
    #[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
    pub fn load_linked_native_plugins<'a>(
        &mut self,
        keys: impl IntoIterator<Item = &'a str>,
    ) -> Result<(), acacia_dylib::PluginFault> {
        #[cfg(feature = "profiler")]
        profiler_service::offer();
        // SAFETY: what links into the engine's executable is the project's own
        // native plugins, which the engine trusts as it trusts the project's
        // scripts.
        let plugins = unsafe { acacia_dylib::linked::LinkedPlugins::load() }?;
        self.world.insert_resource(LinkedNativePlugins(plugins));
        for key in keys {
            self.register_embedded_native_plugin(key);
        }
        Ok(())
    }

    /// Notify the scripting host that a plugin library is no longer resolvable.
    /// No-op if no notifier/hook is registered.
    #[cfg(all(not(target_arch = "wasm32"), feature = "native-plugin-dylib"))]
    pub(crate) fn notify_plugin_unregistered(&mut self, name: &str) {
        if let Some(mut paths) = self.world.get_resource_mut::<PluginImportPaths>() {
            paths.0.remove(name);
        }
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

    #[cfg(all(not(target_arch = "wasm32"), feature = "hot-reload"))]
    pub fn reload_native_plugin(&mut self, name: &str, path: &Path) -> Result<(), acacia_dylib::DylibError> {
        let mut registry = self
            .world
            .get_resource_mut::<DylibRegistry>()
            .ok_or_else(|| acacia_dylib::DylibError::NotLoaded { name: name.into() })?;
        // SAFETY: `path` is the rebuilt image of the project plugin `name`,
        // which `load_dylib_plugin` already loaded as trusted project code; the
        // new build carries the same trust.
        let image = unsafe { registry.reload(name, path) }?;
        tracing::info!(
            "Hot-reloaded native plugin '{}' v{}",
            image.metadata().name,
            image.metadata().version
        );
        let import_name = self
            .world
            .get_resource::<PluginLibraries>()
            .and_then(|plugins| plugins.names.get(name).cloned());
        if let Some(import_name) = import_name {
            if self.scripting_host_connected() {
                self.world
                    .resource_mut::<PluginLibraries>()
                    .images
                    .push(alloc::sync::Arc::clone(&image));
            }
            self.notify_plugin_registered(&import_name, image.loaded_image_path());
        }
        Ok(())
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
    /// has for native plugins.
    #[cfg(all(not(target_arch = "wasm32"), feature = "hot-reload"))]
    pub fn process_lib_reloads(&mut self) {
        let Some(mut watcher) = self.world.get_resource_mut::<DylibWatcher>() else {
            return;
        };
        let events = match watcher.0.poll() {
            Ok(events) => events,
            Err(errors) => {
                for error in errors {
                    tracing::warn!("Native plugin watcher failed; reconciliation queued: {error}");
                }
                return;
            }
        };
        if events.is_empty() {
            return;
        }
        if self.world.get_resource::<DylibRegistry>().is_none() {
            if let Some(mut watcher) = self.world.get_resource_mut::<DylibWatcher>() {
                watcher.0.request_rescan();
            }
            return;
        }
        let mut retry = false;
        for event in events {
            match self.reload_native_plugin(&event.name, &event.path) {
                Ok(()) => {}
                Err(e) => {
                    tracing::warn!("Failed to hot-reload '{}': {}", event.name, e);
                    retry = true;
                }
            }
        }
        if retry && let Some(mut watcher) = self.world.get_resource_mut::<DylibWatcher>() {
            watcher.0.request_rescan();
        }
    }
}
