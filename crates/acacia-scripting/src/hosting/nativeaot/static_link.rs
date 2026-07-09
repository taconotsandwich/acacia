use super::{ManagedInitFn, ManagedVersionFn, NativeAotRuntime};
use crate::data_dispatch::{DataEvictFn, DataLoadFn, DataReloadFn};
use crate::dispatch::{
    ManagedApplyProjectRendererFn, ManagedPlayEnterFn, ManagedPlayExitFn, ManagedPlayFreeFn,
    OnAwakeFn, OnDestroyFn, OnDisableFn, OnEnableFn, OnFixedUpdateFn, OnLateUpdateFn, OnStartFn,
    OnSyncFromEcsFn, OnSyncToEcsFn, OnUpdateFn, ScriptFrameFn, SwapEventsFn,
};
#[cfg(feature = "acacia-physics2d")]
use crate::dispatch::{OnCollision2DFn, OnTrigger2DFn};
#[cfg(feature = "acacia-physics3d")]
use crate::dispatch::{OnCollision3DFn, OnTrigger3DFn};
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
            fn managed_on_start();
            fn managed_on_update();
            fn managed_on_fixed_update();
            fn managed_on_late_update();
            fn managed_on_destroy();
            fn managed_on_awake();
            fn managed_begin_script_frame();
            fn managed_end_script_frame();
            fn managed_on_enable();
            fn managed_on_disable();
            #[cfg(feature = "acacia-physics3d")]
            fn managed_on_collision_3d();
            #[cfg(feature = "acacia-physics3d")]
            fn managed_on_trigger_3d();
            #[cfg(feature = "acacia-physics2d")]
            fn managed_on_collision_2d();
            #[cfg(feature = "acacia-physics2d")]
            fn managed_on_trigger_2d();
            fn managed_sync_from_ecs();
            fn managed_sync_to_ecs();
            fn managed_swap_events();
            fn managed_data_load();
            fn managed_data_evict();
            fn managed_data_reload();
            fn managed_play_enter();
            fn managed_play_exit();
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
                on_start: bind!(managed_on_start as OnStartFn),
                on_update: bind!(managed_on_update as OnUpdateFn),
                on_fixed_update: bind!(managed_on_fixed_update as OnFixedUpdateFn),
                on_late_update: bind!(managed_on_late_update as OnLateUpdateFn),
                on_destroy: bind!(managed_on_destroy as OnDestroyFn),
                on_awake: bind!(managed_on_awake as OnAwakeFn),
                begin_script_frame: bind!(managed_begin_script_frame as ScriptFrameFn),
                end_script_frame: bind!(managed_end_script_frame as ScriptFrameFn),
                on_enable: bind!(managed_on_enable as OnEnableFn),
                on_disable: bind!(managed_on_disable as OnDisableFn),
                #[cfg(feature = "acacia-physics3d")]
                on_collision_3d: Some(bind!(managed_on_collision_3d as OnCollision3DFn)),
                #[cfg(not(feature = "acacia-physics3d"))]
                on_collision_3d: None,
                #[cfg(feature = "acacia-physics3d")]
                on_trigger_3d: Some(bind!(managed_on_trigger_3d as OnTrigger3DFn)),
                #[cfg(not(feature = "acacia-physics3d"))]
                on_trigger_3d: None,
                #[cfg(feature = "acacia-physics2d")]
                on_collision_2d: Some(bind!(managed_on_collision_2d as OnCollision2DFn)),
                #[cfg(not(feature = "acacia-physics2d"))]
                on_collision_2d: None,
                #[cfg(feature = "acacia-physics2d")]
                on_trigger_2d: Some(bind!(managed_on_trigger_2d as OnTrigger2DFn)),
                #[cfg(not(feature = "acacia-physics2d"))]
                on_trigger_2d: None,
                on_sync_from_ecs: bind!(managed_sync_from_ecs as OnSyncFromEcsFn),
                on_sync_to_ecs: bind!(managed_sync_to_ecs as OnSyncToEcsFn),
                swap_events: bind!(managed_swap_events as SwapEventsFn),
                data_load: bind!(managed_data_load as DataLoadFn),
                data_evict: bind!(managed_data_evict as DataEvictFn),
                data_reload: bind!(managed_data_reload as DataReloadFn),
                play_enter: bind!(managed_play_enter as ManagedPlayEnterFn),
                play_exit: bind!(managed_play_exit as ManagedPlayExitFn),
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
