use super::*;
use std::ptr::null_mut;

const MONO: sdk::FfiAudioProcessorFormat = sdk::FfiAudioProcessorFormat {
    max_frames: 64,
    channels: 1,
    sample_rate: 48_000,
};

fn value(kind: u32) -> sdk::FfiAudioEffectParameterValueView {
    sdk::FfiAudioEffectParameterValueView {
        kind,
        float_value: 0.0,
        int_value: 0,
        bool_value: 0,
        data: std::ptr::null(),
        data_len: 0,
    }
}

/// Creates one instance through the descriptor, as a host would.
fn create_instance(callbacks: &sdk::FfiAudioProcessorDescriptor, format: &sdk::FfiAudioProcessorFormat) -> *mut u8 {
    assert!(!callbacks.context.is_null(), "the descriptor carries its context");
    let create = callbacks.create.expect("create");
    let mut instance = null_mut();
    // SAFETY: the context is the descriptor's own and still alive, the format
    // is live for the call and the instance slot is writable.
    assert_eq!(unsafe { create(callbacks.context, format, &mut instance) }, 1);
    instance
}

/// Destroys the instance, then releases the context it was created from.
fn destroy_and_release(callbacks: &sdk::FfiAudioProcessorDescriptor, instance: *mut u8) {
    let destroy = callbacks.destroy.expect("destroy");
    let release = callbacks.release_context.expect("release_context");
    // SAFETY: the instance came from this descriptor's `create` and is
    // destroyed once; the context outlived it and is released once after it.
    unsafe {
        destroy(instance);
        release(callbacks.context);
    }
}

#[test]
fn effect_descriptor_runs_an_instance_from_create_to_release() {
    let counters = Arc::new(Counters::default());
    let parameters = parameters();
    let effect = descriptor(&counters, &parameters);
    assert_eq!((effect.parameters, effect.parameter_count), (parameters.as_ptr(), 4));
    let callbacks = effect.processor;
    let instance = create_instance(&callbacks, &MONO);
    assert_eq!(counters.created.load(Ordering::Relaxed), 1);

    let curve = [5_u8];
    let settings = [
        sdk::FfiAudioEffectParameterValueView {
            float_value: 2.0,
            ..value(0)
        },
        sdk::FfiAudioEffectParameterValueView {
            int_value: 3,
            ..value(1)
        },
        sdk::FfiAudioEffectParameterValueView {
            bool_value: 1,
            ..value(2)
        },
        sdk::FfiAudioEffectParameterValueView {
            data: curve.as_ptr(),
            data_len: 1,
            ..value(3)
        },
    ];
    let set_param = callbacks.set_param.expect("set_param");
    for (index, setting) in (0..).zip(&settings) {
        // SAFETY: the instance is live, and the value and its data outlive the call.
        assert_eq!(unsafe { set_param(instance, index, setting) }, 1, "parameter {index}");
    }
    let process = callbacks.process.expect("process");
    let mut samples = [1.0_f32, 2.0];
    // SAFETY: the instance is live and the buffer holds `frames * channels` samples.
    assert_eq!(unsafe { process(instance, samples.as_mut_ptr(), 2) }, 1);
    assert_eq!(samples, [30.0, 60.0], "gain 2 x steps 3 x enabled x curve 5");

    let (mut latency, mut tail) = (0, 0);
    let latency_frames = callbacks.latency_frames.expect("latency_frames");
    let tail_frames = callbacks.tail_frames.expect("tail_frames");
    // SAFETY: the instance is live and both frame counts are writable.
    unsafe {
        assert_eq!(latency_frames(instance, &mut latency), 1);
        assert_eq!(tail_frames(instance, &mut tail), 1);
    }
    assert_eq!((latency, tail), (3, 16));

    let reset = callbacks.reset.expect("reset");
    let mut after_reset = [1.0_f32, 2.0];
    // SAFETY: the instance is live and the buffer holds `frames * channels` samples.
    unsafe {
        assert_eq!(reset(instance), 1);
        assert_eq!(process(instance, after_reset.as_mut_ptr(), 2), 1);
    }
    assert_eq!(after_reset, [0.0, 0.0], "reset clears the gain");

    destroy_and_release(&callbacks, instance);
    assert_eq!(counters.destroyed.load(Ordering::Relaxed), 1);
    assert_eq!(counters.released.load(Ordering::Relaxed), 1);
}

#[test]
fn parameters_describe_one_of_each_kind() {
    let parameters = parameters();
    let names: Vec<&[u8]> = parameters
        .iter()
        // SAFETY: each name points at a static string of `name_len` bytes.
        .map(|parameter| unsafe { std::slice::from_raw_parts(parameter.name, parameter.name_len as usize) })
        .collect();
    assert_eq!(names, [&b"gain"[..], b"steps", b"enabled", b"curve"]);
    for (shape, parameter) in (0..).zip(&parameters) {
        let expected = sdk::FfiAudioEffectParameterInfo {
            shape,
            float_min: 0.0,
            float_max: 4.0,
            float_default: 1.0,
            int_min: -4,
            int_max: 4,
            int_default: 1,
            data_max_bytes: 8,
            bool_default: 1,
        };
        assert_eq!(parameter.info, expected);
        // SAFETY: the default is a static byte string of `data_default_len` bytes.
        let default =
            unsafe { std::slice::from_raw_parts(parameter.data_default, parameter.data_default_len as usize) };
        assert_eq!(default, [1]);
    }
}

#[test]
fn factory_hands_the_constructor_the_test_effect() {
    let counters = Arc::new(Counters::default());
    let (name, parameter_count) = factory(&counters, |name, effect| {
        let release = effect.processor.release_context.expect("release_context");
        // SAFETY: the context made no instance and is released once.
        unsafe { release(effect.processor.context) };
        Ok::<_, ()>((name.to_owned(), effect.parameter_count))
    });
    assert_eq!((name.as_str(), parameter_count), ("test", 4));
    assert_eq!(counters.released.load(Ordering::Relaxed), 1);
}

#[test]
fn spatial_descriptor_delays_stereo_frames_by_three() {
    let counters = Arc::new(Counters::default());
    let spatial = spatial_descriptor(&counters);
    let callbacks = spatial.processor;
    assert!(callbacks.set_param.is_none(), "a spatializer takes no parameters");
    let stereo = sdk::FfiAudioProcessorFormat { channels: 2, ..MONO };
    let instance = create_instance(&callbacks, &stereo);

    let set_direction = spatial.set_direction.expect("set_direction");
    let process = callbacks.process.expect("process");
    let mut samples = [1.0_f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
    // SAFETY: the instance is live and the buffer holds `frames * channels` samples.
    unsafe {
        assert_eq!(set_direction(instance, 0.5, 0.25), 1);
        assert_eq!(process(instance, samples.as_mut_ptr(), 4), 1);
    }
    assert_eq!(samples, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.75, 3.5]);

    destroy_and_release(&callbacks, instance);
    assert_eq!(counters.destroyed.load(Ordering::Relaxed), 1);
    assert_eq!(counters.released.load(Ordering::Relaxed), 1);
}

#[test]
fn spatial_factory_hands_the_constructor_the_native_spatializer() {
    let counters = Arc::new(Counters::default());
    let name = spatial_factory(&counters, |name, spatial| {
        assert!(spatial.set_direction.is_some());
        let release = spatial.processor.release_context.expect("release_context");
        // SAFETY: the context made no instance and is released once.
        unsafe { release(spatial.processor.context) };
        Ok::<_, ()>(name.to_owned())
    });
    assert_eq!(name, "native spatial");
    assert_eq!(counters.released.load(Ordering::Relaxed), 1);
}

#[test]
fn instance_bytes_is_the_size_of_one_instance() {
    assert_eq!(instance_bytes(), size_of::<Processor>());
}
