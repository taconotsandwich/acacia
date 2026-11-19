use crate::processor::{NativeDspFactory, NativeSpatializerFactory, sdk};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

#[derive(Default)]
pub struct Counters {
    pub created: AtomicUsize,
    pub destroyed: AtomicUsize,
    pub released: AtomicUsize,
    pub process_fails: AtomicBool,
    pub setter_fails: AtomicBool,
    pub reset_fails: AtomicBool,
    pub create_fails: AtomicBool,
    pub query_fails: AtomicBool,
    pub direction_fails: AtomicBool,
    pub latency_changes: AtomicBool,
}

struct Context(Arc<Counters>);
struct Processor {
    counters: Arc<Counters>,
    channels: usize,
    gain: f32,
    steps: i32,
    enabled: bool,
    data: [u8; 8],
    data_len: usize,
    spatial: bool,
    delay: [[f32; 2]; 3],
    cursor: usize,
}

unsafe extern "C" fn create(
    context: *mut u8,
    format: *const sdk::FfiAudioProcessorFormat,
    out: *mut *mut u8,
) -> u8 {
    // SAFETY: the host passes the registration context, a `Context`.
    let counters = unsafe { &*context.cast::<Context>() }.0.clone();
    counters.created.fetch_add(1, Ordering::Relaxed);
    let failed = counters.create_fails.load(Ordering::Relaxed);
    let processor = Box::new(Processor {
        counters,
        // SAFETY: the host passes a live format for this call.
        channels: unsafe { (*format).channels as usize },
        gain: 0.0,
        steps: 0,
        enabled: false,
        data: [0; 8],
        data_len: 0,
        spatial: false,
        delay: [[0.0; 2]; 3],
        cursor: 0,
    });
    // SAFETY: the host passes a writable instance slot.
    unsafe { *out = Box::into_raw(processor).cast() };
    u8::from(!failed)
}

unsafe extern "C" fn destroy(instance: *mut u8) {
    // SAFETY: the host destroys each instance written by `create` once.
    let processor = unsafe { Box::from_raw(instance.cast::<Processor>()) };
    processor.counters.destroyed.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn release(context: *mut u8) {
    // SAFETY: the host releases the boxed context once, after its instances.
    let context = unsafe { Box::from_raw(context.cast::<Context>()) };
    context.0.released.fetch_add(1, Ordering::Relaxed);
}

unsafe extern "C" fn process(instance: *mut u8, samples: *mut f32, frames: u32) -> u8 {
    // SAFETY: the host passes a live instance, accessed serially.
    let processor = unsafe { &mut *instance.cast::<Processor>() };
    if processor.counters.process_fails.load(Ordering::Relaxed) {
        return 0;
    }
    // SAFETY: the host passes `frames * channels` writable samples.
    let samples =
        unsafe { std::slice::from_raw_parts_mut(samples, frames as usize * processor.channels) };
    if processor.spatial {
        for frame in samples.as_chunks_mut::<2>().0 {
            let output = processor.delay[processor.cursor];
            processor.delay[processor.cursor] =
                [frame[0] * processor.gain, frame[1] * processor.gain];
            frame.copy_from_slice(&output);
            processor.cursor = (processor.cursor + 1) % 3;
        }
        return 1;
    }
    let value = processor.gain
        * processor.steps as f32
        * u8::from(processor.enabled) as f32
        * processor.data[..processor.data_len]
            .first()
            .copied()
            .unwrap_or_default() as f32;
    for sample in samples {
        *sample *= value;
    }
    1
}

unsafe extern "C" fn reset(instance: *mut u8) -> u8 {
    // SAFETY: the host passes a live instance, accessed serially.
    let processor = unsafe { &mut *instance.cast::<Processor>() };
    processor.gain = 0.0;
    processor.delay.fill([0.0; 2]);
    processor.cursor = 0;
    if processor.counters.reset_fails.load(Ordering::Relaxed) {
        0
    } else {
        1
    }
}

unsafe extern "C" fn set_param(
    instance: *mut u8,
    index: u32,
    value: *const sdk::FfiAudioProcessorValue,
) -> u8 {
    // SAFETY: the host passes a live instance, accessed serially.
    let processor = unsafe { &mut *instance.cast::<Processor>() };
    // SAFETY: the host passes a live value for this call.
    let value = unsafe { &*value };
    if processor.counters.setter_fails.load(Ordering::Relaxed) {
        return 0;
    }
    match (index, value.kind) {
        (0, 0) => processor.gain = value.float_value,
        (1, 1) => processor.steps = value.int_value,
        (2, 2) => processor.enabled = value.bool_value == 1,
        (3, 3) if value.data_len <= 8 => {
            processor.data_len = value.data_len as usize;
            if processor.data_len != 0 {
                // SAFETY: the host passes data readable for `data_len` bytes.
                processor.data[..processor.data_len].copy_from_slice(unsafe {
                    std::slice::from_raw_parts(value.data, processor.data_len)
                });
            }
        }
        _ => return 0,
    }
    1
}

unsafe extern "C" fn tail(instance: *mut u8, frames: *mut u64) -> u8 {
    // SAFETY: the host passes a live instance.
    if unsafe { &*instance.cast::<Processor>() }
        .counters
        .query_fails
        .load(Ordering::Relaxed)
    {
        return 0;
    }
    // SAFETY: the host passes a writable frame count.
    unsafe {
        *frames = 16;
    }
    1
}
unsafe extern "C" fn latency(instance: *mut u8, frames: *mut u64) -> u8 {
    // SAFETY: the host passes a live instance.
    let processor = unsafe { &*instance.cast::<Processor>() };
    // SAFETY: the host passes a writable frame count.
    unsafe {
        *frames = if processor.counters.latency_changes.load(Ordering::Relaxed) {
            4
        } else {
            3
        };
    }
    1
}

pub fn descriptor(
    counters: &Arc<Counters>,
    parameters: &[sdk::FfiAudioProcessorParameter],
) -> sdk::FfiAudioDspDescriptor {
    sdk::FfiAudioDspDescriptor {
        processor: sdk::FfiAudioProcessorDescriptor {
            context: Box::into_raw(Box::new(Context(counters.clone()))).cast(),
            create: Some(create),
            destroy: Some(destroy),
            process: Some(process),
            reset: Some(reset),
            latency_frames: Some(latency),
            tail_frames: Some(tail),
            set_param: Some(set_param),
            release_context: Some(release),
            ..Default::default()
        },
        parameters: parameters.as_ptr(),
        parameter_count: parameters.len() as u32,
    }
}

pub fn parameters() -> Vec<sdk::FfiAudioProcessorParameter> {
    ["gain", "steps", "enabled", "curve"]
        .iter()
        .enumerate()
        .map(|(kind, name)| sdk::FfiAudioProcessorParameter {
            info: sdk::FfiAudioDspParam {
                kind: kind as u32,
                float_min: 0.0,
                float_max: 4.0,
                float_default: 1.0,
                int_min: -4,
                int_max: 4,
                int_default: 1,
                bool_default: 1,
                data_max_bytes: 8,
            },
            name: name.as_ptr(),
            name_len: name.len() as u32,
            data_default: b"\x01".as_ptr(),
            data_default_len: 1,
        })
        .collect()
}

pub fn factory(counters: &Arc<Counters>) -> NativeDspFactory {
    let parameters = parameters();
    // SAFETY: the descriptor and its parameters outlive the call, and the
    // callbacks above follow the SDK contract.
    unsafe {
        NativeDspFactory::from_descriptor(
            "test",
            &descriptor(counters, &parameters),
            &crate::AudioMemory::default(),
        )
    }
    .unwrap()
}

unsafe extern "C" fn direction(instance: *mut u8, azimuth: f32, elevation: f32) -> u8 {
    // SAFETY: the host passes a live instance, accessed serially.
    let processor = unsafe { &mut *instance.cast::<Processor>() };
    if processor.counters.direction_fails.load(Ordering::Relaxed) {
        return 0;
    }
    processor.spatial = true;
    processor.gain = 1.0 + azimuth + elevation;
    1
}

pub fn spatial_descriptor(counters: &Arc<Counters>) -> sdk::FfiAudioSpatializerDescriptor {
    let mut processor = descriptor(counters, &[]).processor;
    processor.set_param = None;
    sdk::FfiAudioSpatializerDescriptor {
        processor,
        set_direction: Some(direction),
    }
}

pub fn spatial_factory(counters: &Arc<Counters>) -> NativeSpatializerFactory {
    // SAFETY: the descriptor outlives the call, and the callbacks above follow
    // the SDK contract.
    unsafe {
        NativeSpatializerFactory::from_descriptor(
            "native spatial",
            &spatial_descriptor(counters),
            &crate::AudioMemory::default(),
        )
    }
    .unwrap()
}

pub fn instance_bytes() -> usize {
    size_of::<Processor>()
}
