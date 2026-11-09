use super::NativeAotRuntime;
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
        //
        // The parameterless entries are declared `safe`: they take no pointer
        // and report a wrong runtime state as a status code, so any call is
        // sound. This is the promise `resolve` documents for the `dlopen` path.
        unsafe extern "C" {
            fn acacia_managed_init(field_map_ptr: *const u8, field_map_len: i32) -> i32;
            safe fn acacia_managed_version() -> i32;
            fn managed_script_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32;
            fn managed_data_load(
                asset_id_ptr: *const u8,
                asset_id_len: i32,
                type_id: u64,
                payload_ptr: *const u8,
                payload_len: i32,
            ) -> i32;
            fn managed_data_evict(asset_id_ptr: *const u8, asset_id_len: i32) -> i32;
            fn managed_data_reload(
                asset_id_ptr: *const u8,
                asset_id_len: i32,
                payload_ptr: *const u8,
                payload_len: i32,
            ) -> i32;
            fn managed_play_enter(
                buf_ptr: *const u8,
                buf_len: i32,
                out_buf_ptr: *mut *mut u8,
                out_buf_len: *mut i32,
            ) -> i32;
            safe fn managed_play_begin_generation() -> i32;
            safe fn managed_play_begin_exit() -> i32;
            safe fn managed_play_exit() -> i32;
            fn managed_play_free(ptr: *mut u8);
        }

        // Each declaration above has the signature of the field it fills, so
        // the items coerce to the field types without a cast.
        Ok(Self {
            init: acacia_managed_init,
            version: acacia_managed_version,
            dispatch_packet: managed_script_dispatch_packet,
            data_load: managed_data_load,
            data_evict: managed_data_evict,
            data_reload: managed_data_reload,
            play_enter: managed_play_enter,
            play_begin_generation: managed_play_begin_generation,
            play_begin_exit: managed_play_begin_exit,
            play_exit: managed_play_exit,
            play_free: managed_play_free,
            // No dynamic native-plugin loading on iOS -- see the note above.
            register_plugin_library: None,
            unregister_plugin_library: None,
        })
    }
}
