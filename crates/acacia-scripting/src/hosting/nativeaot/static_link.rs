use super::{ManagedInitFn, ManagedVersionFn, NativeAotRuntime};
use crate::data_dispatch::{DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayEnterFn, ManagedPlayFreeFn,
    ManagedScriptDispatchPacketFn,
};
use crate::hosting::runtime::ScriptingError;

impl NativeAotRuntime {
    /// Bind to the NativeAOT managed runtime that is statically linked into the
    /// app binary. iOS cannot `dlopen` an app-private library, so the managed
    /// archive (`GameAssembly.a`) is force-loaded into the executable at build
    /// time and its `[UnmanagedCallersOnly]` exports become ordinary linked
    /// symbols. Reference them directly instead of resolving via `dlsym`.
    ///
    /// The iOS app link fails unless the managed archive is present, so reaching
    /// this code path implies every symbol below is resolved to a real address.
    pub fn from_static() -> Result<Self, ScriptingError> {
        // Lifecycle symbols provided at link time by the force-loaded managed
        // archive. Unlike the optional `dlsym` resolution, a missing symbol here
        // surfaces as a link error rather than a silent `None`.
        //
        // The native-plugin registration hooks are deliberately NOT bound on
        // iOS: the platform performs no `dlopen`-based plugin loading, so
        // NativeAOT trims `managed_{,un}register_plugin_library` from the iOS
        // runtime build. Referencing them would leave the final app link with
        // undefined symbols. They stay `None` -- exactly the state the `dlopen`
        // loader produces when a managed build omits the pair.
        extern "C" {
            fn acacia_managed_init();
            fn acacia_managed_version();
            fn managed_script_dispatch_packet();
            fn managed_data_load();
            fn managed_data_evict();
            fn managed_data_reload();
            fn managed_play_enter();
            fn managed_play_begin_generation() -> i32;
            fn managed_play_begin_exit() -> i32;
            fn managed_play_exit() -> i32;
            fn managed_play_free();
            fn managed_apply_project_renderer();
        }

        // Reinterpret each linked symbol as its typed function-pointer alias.
        // The `as` cast coerces the zero-sized fn item to a pointer, and
        // `transmute` retypes it to the alias (a same-size fn pointer; the size
        // equality is checked at compile time).
        macro_rules! bind {
            ($sym:ident as $ty:ty) => {
                std::mem::transmute::<unsafe extern "C" fn(), $ty>($sym as unsafe extern "C" fn())
            };
        }

        // Safety: every managed export uses the C ABI described by its alias —
        // the same contract the `dlopen` loader resolves against — so the
        // reinterpretation is sound, and the linker guarantees non-null
        // addresses.
        unsafe {
            Ok(Self {
                init: bind!(acacia_managed_init as ManagedInitFn),
                version: bind!(acacia_managed_version as ManagedVersionFn),
                dispatch_packet: bind!(
                    managed_script_dispatch_packet as ManagedScriptDispatchPacketFn
                ),
                data_load: bind!(managed_data_load as DataLoadFn),
                data_evict: bind!(managed_data_evict as DataEvictFn),
                data_reload: bind!(managed_data_reload as DataReloadFn),
                play_enter: bind!(managed_play_enter as ManagedPlayEnterFn),
                play_begin_generation: managed_play_begin_generation,
                play_begin_exit: managed_play_begin_exit,
                play_exit: managed_play_exit,
                play_free: bind!(managed_play_free as ManagedPlayFreeFn),
                // The startup project-renderer merge is a `[UnmanagedCallersOnly]`
                // export in the same managed class as the play-lifecycle hooks
                // above, so the force-loaded iOS archive always provides it.
                apply_project_renderer: Some(bind!(
                    managed_apply_project_renderer as ManagedApplyProjectRendererFn
                )),
                // No dynamic native-plugin loading on iOS -- see the note above.
                register_plugin_library: None,
                unregister_plugin_library: None,
            })
        }
    }
}
