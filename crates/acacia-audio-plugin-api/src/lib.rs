#![no_std]
#![forbid(unsafe_code)]

//! The native callback ABI shared by audio plugins and the engine.
//!
//! Callbacks use the C calling convention and must never unwind across it.
//! A callback returning a status byte returns 1 for success and 0 for failure.
//! `create` runs off the render thread, receives a fixed format, and writes a
//! non-null instance on success. Any non-null instance it writes, including on
//! failure, must be destroyable. `destroy` runs off the render thread, after
//! reclamation for installed instances.
//! The registration's `context` stays alive until `release_context` runs, after
//! its final instance has been destroyed. A rejected registration retains no
//! context: the caller still owns it and no release callback is invoked.
//!
//! `process`, `reset`, parameter setters, frame queries and direction updates
//! can run on the audio thread. They must not allocate, free, block or panic.
//! Each instance is accessed serially, but distinct instances may be created,
//! processed and destroyed on different threads. Registration context must
//! therefore support concurrent creation. Creation and destruction may allocate.
//!
//! Process buffers contain `frames * channels` interleaved f32 samples and are
//! writable only for that call. Parameter data is likewise borrowed only for
//! the setter call; processors must copy it into storage reserved at creation.
//! The host owns parameter values; plugins cannot independently mutate them.
//! Names and parameter defaults are copied while registering. Latency and tail
//! queries write sample frames at the format's sample rate; a missing query
//! means zero. Tail queries must cover the full allowed parameter ranges so
//! automation cannot truncate a tail. DSPs use the host's channel count;
//! spatializers use stereo frames and radians for azimuth/elevation. Their
//! processing latency must remain constant across direction changes. Callbacks
//! are native addresses, or indices
//! into the engine's own Wasm function table, never another runtime's table.

include!("../../../bindings/output/ffi_acacia_audio_plugin_api.rs");

/// The processor and plugin descriptor ABI accepted by native and browser hosts.
pub const AUDIO_PROCESSOR_ABI_VERSION: u32 = 0;

/// Export immutable `FfiAudioPluginDescriptor` data at this symbol. Its ABI and
/// full table are checked before invoking any factory callback. Exactly one
/// factory callback is present per processor. Each factory writes a fresh owned
/// registration; even a failed factory's non-null context must be releasable by
/// its `release_context` callback. Metadata stays readable until context release.
pub const AUDIO_PLUGIN_DESCRIPTOR_SYMBOL: &[u8] = b"acacia_audio_plugin\0";

impl Default for FfiAudioProcessorDescriptor {
    fn default() -> Self {
        Self {
            abi_version: AUDIO_PROCESSOR_ABI_VERSION,
            struct_size: core::mem::size_of::<Self>() as u32,
            context: core::ptr::null_mut(),
            create: None,
            destroy: None,
            process: None,
            reset: None,
            latency_frames: None,
            tail_frames: None,
            set_param: None,
            release_context: None,
        }
    }
}
