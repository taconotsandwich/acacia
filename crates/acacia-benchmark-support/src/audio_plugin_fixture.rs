use std::alloc::{Layout, alloc, dealloc};
use std::ffi::{c_char, c_int, c_void};
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};

use acacia_audio_plugin_api::{
    AUDIO_PROCESSOR_ABI_VERSION, FfiAudioEffectDescriptor, FfiAudioPluginDescriptor, FfiAudioPluginProcessor,
    FfiAudioProcessorDescriptor, FfiAudioProcessorFormat, FfiAudioSpatializerDescriptor,
};

static CREATED: AtomicU32 = AtomicU32::new(0);
static DESTROYED: AtomicU32 = AtomicU32::new(0);
static RELEASED: AtomicU32 = AtomicU32::new(0);
static FACTORIES: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
struct Instance {
    channels: u32,
    gain: f32,
}

unsafe extern "C" fn create(context: *mut u8, format: *const FfiAudioProcessorFormat, out: *mut *mut u8) -> u8 {
    // SAFETY: `Layout::new::<Instance>()` is non-zero sized.
    let raw = unsafe { alloc(Layout::new::<Instance>()) }.cast::<Instance>();
    if raw.is_null() {
        return 0;
    }
    // SAFETY: the host passes valid pointers for `context`, `format`, and `out`.
    unsafe {
        raw.write(Instance {
            channels: (*format).channels,
            gain: f32::from(*context),
        });
        *out = raw.cast::<u8>();
    }
    CREATED.fetch_add(1, Ordering::SeqCst);
    1
}

unsafe extern "C" fn destroy(value: *mut u8) {
    if !value.is_null() {
        // SAFETY: `value` was allocated by `create` with `Layout::new::<Instance>()`.
        unsafe { dealloc(value, Layout::new::<Instance>()) };
    }
    DESTROYED.fetch_add(1, Ordering::SeqCst);
}

unsafe extern "C" fn release(context: *mut u8) {
    if !context.is_null() {
        // SAFETY: `context` was allocated by `descriptor` with `Layout::new::<u8>()`.
        unsafe { dealloc(context, Layout::new::<u8>()) };
    }
    RELEASED.fetch_add(1, Ordering::SeqCst);
}

unsafe extern "C" fn process(value: *mut u8, samples: *mut f32, frames: u32) -> u8 {
    // SAFETY: `value` is a live `Instance` and `samples` holds `frames * channels` floats.
    unsafe {
        let state = &*value.cast::<Instance>();
        let count = (frames as usize).saturating_mul(state.channels as usize);
        for index in 0..count {
            *samples.add(index) *= state.gain;
        }
    }
    1
}

unsafe extern "C" fn reset(_value: *mut u8) -> u8 {
    1
}

unsafe extern "C" fn direction(_value: *mut u8, _azimuth: f32, _elevation: f32) -> u8 {
    1
}

fn descriptor(gain: u8) -> FfiAudioProcessorDescriptor {
    // SAFETY: `Layout::new::<u8>()` is non-zero sized.
    let context = unsafe { alloc(Layout::new::<u8>()) };
    if !context.is_null() {
        // SAFETY: `context` points to one writable allocated byte.
        unsafe { context.write(gain) };
    }
    FACTORIES.fetch_add(1, Ordering::SeqCst);
    FfiAudioProcessorDescriptor {
        abi_version: AUDIO_PROCESSOR_ABI_VERSION,
        struct_size: size_of::<FfiAudioProcessorDescriptor>() as u32,
        context,
        create: Some(create),
        destroy: Some(destroy),
        process: Some(process),
        reset: Some(reset),
        latency_frames: None,
        tail_frames: None,
        set_param: None,
        release_context: Some(release),
    }
}

unsafe extern "C" fn dsp(out: *mut FfiAudioEffectDescriptor) -> u8 {
    #[cfg(mode = "6")]
    let gain = {
        unsafe extern "C" {
            fn fixture_dependency() -> c_int;
        }
        // SAFETY: `fixture_dependency` is provided by the linked sibling library.
        unsafe { fixture_dependency() as u8 }
    };
    #[cfg(not(mode = "6"))]
    let gain = 2;

    let result = FfiAudioEffectDescriptor {
        processor: descriptor(gain),
        parameters: ptr::null(),
        parameter_count: 0,
    };
    let ok = u8::from(!result.processor.context.is_null());
    // SAFETY: the host passes a writable `FfiAudioEffectDescriptor` pointer.
    unsafe { out.write(result) };
    ok
}

unsafe extern "C" fn spatial(out: *mut FfiAudioSpatializerDescriptor) -> u8 {
    let result = FfiAudioSpatializerDescriptor {
        processor: descriptor(3),
        set_direction: if cfg!(mode = "2") { None } else { Some(direction) },
    };
    let ok = if cfg!(mode = "4") {
        0
    } else {
        u8::from(!result.processor.context.is_null())
    };
    // SAFETY: the host passes a writable `FfiAudioSpatializerDescriptor` pointer.
    unsafe { out.write(result) };
    ok
}

#[repr(transparent)]
struct SyncProcessors([FfiAudioPluginProcessor; 2]);

// SAFETY: the table holds static read-only byte pointers and function pointers.
unsafe impl Sync for SyncProcessors {}

#[repr(transparent)]
pub struct SyncDescriptor(FfiAudioPluginDescriptor);

// SAFETY: the descriptor holds static read-only pointers into this library.
unsafe impl Sync for SyncDescriptor {}

const GAIN_NAME: &[u8] = b"gain";
const POSITION_NAME: &[u8] = b"position";
const PLUGIN_NAME: &[u8] = b"fixture";

static PROCESSORS: SyncProcessors = SyncProcessors([
    FfiAudioPluginProcessor {
        name: GAIN_NAME.as_ptr(),
        name_len: GAIN_NAME.len() as u32,
        create_effect: Some(dsp),
        create_spatializer: None,
    },
    FfiAudioPluginProcessor {
        name: if cfg!(mode = "3") {
            GAIN_NAME.as_ptr()
        } else {
            POSITION_NAME.as_ptr()
        },
        name_len: if cfg!(mode = "3") {
            GAIN_NAME.len() as u32
        } else {
            POSITION_NAME.len() as u32
        },
        create_effect: None,
        create_spatializer: Some(spatial),
    },
]);

#[cfg_attr(mode = "5", unsafe(export_name = "wrong_symbol"))]
#[cfg_attr(not(mode = "5"), unsafe(export_name = "acacia_audio_plugin"))]
pub static MANIFEST: SyncDescriptor = SyncDescriptor(FfiAudioPluginDescriptor {
    abi_version: AUDIO_PROCESSOR_ABI_VERSION + if cfg!(mode = "1") { 1 } else { 0 },
    struct_size: size_of::<FfiAudioPluginDescriptor>() as u32,
    name: PLUGIN_NAME.as_ptr(),
    name_len: PLUGIN_NAME.len() as u32,
    processors: PROCESSORS.0.as_ptr(),
    processor_count: 2,
});

const PROBE_FILE: &[u8] = concat!(env!("ACACIA_AUDIO_PLUGIN_PROBE_FILE"), "\0").as_bytes();

fn push_u32(buffer: &mut [u8; 64], length: &mut usize, mut value: u32) {
    let mut digits = [0u8; 10];
    let mut count = 0usize;
    loop {
        digits[count] = b'0' + (value % 10) as u8;
        count += 1;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    while count > 0 {
        count -= 1;
        buffer[*length] = digits[count];
        *length += 1;
    }
}

extern "C" fn unloaded() {
    unsafe extern "C" {
        fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
        fn fwrite(ptr: *const c_void, size: usize, nmemb: usize, stream: *mut c_void) -> usize;
        fn fclose(stream: *mut c_void) -> c_int;
        fn abort() -> !;
    }

    let mut line = [0u8; 64];
    let mut len = 0usize;
    let counts = [
        CREATED.load(Ordering::SeqCst),
        DESTROYED.load(Ordering::SeqCst),
        RELEASED.load(Ordering::SeqCst),
        FACTORIES.load(Ordering::SeqCst),
    ];
    for (index, count) in counts.into_iter().enumerate() {
        if index > 0 {
            line[len] = b' ';
            len += 1;
        }
        push_u32(&mut line, &mut len, count);
    }
    line[len] = b'\n';
    len += 1;

    // SAFETY: `PROBE_FILE` and `c"a"` are NUL-terminated; `line[..len]` is initialized.
    unsafe {
        let file = fopen(PROBE_FILE.as_ptr().cast::<c_char>(), c"a".as_ptr());
        if file.is_null() {
            abort();
        }
        let _ = fwrite(line.as_ptr().cast::<c_void>(), 1, len, file);
        let _ = fclose(file);
    }
}

#[cfg(target_os = "linux")]
#[used]
#[unsafe(link_section = ".fini_array")]
static UNLOADED: extern "C" fn() = unloaded;

#[cfg(target_os = "macos")]
#[used]
#[unsafe(link_section = "__DATA,__mod_term_func")]
static UNLOADED: extern "C" fn() = unloaded;
