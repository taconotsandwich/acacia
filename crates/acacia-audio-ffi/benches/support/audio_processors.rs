use acacia_audio::{self, Audio, AudioClip, AudioMixer, AudioMixerSettings, AudioPlayOptions, engine::AudioState};
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ecs::World;
use acacia_script_cs::ffi::world_ptr::enter_world;
use acacia_script_cs::hosting::runtime::CoreClrRuntime;
use std::path::Path;
use std::{sync::Arc, time::Duration};

const PROBE: &str = "ScriptTestAssembly.AudioProcessorProbe, ScriptTestAssembly";

pub(crate) type BatchHook = fn(&mut dyn FnMut(), usize, u32) -> BatchMeasurement;

#[derive(Default)]
pub(crate) struct BatchMeasurement {
    pub maximum: Duration,
    pub deadline_misses: u64,
}

#[derive(Default)]
pub(crate) struct Measurement {
    pub allocated_bytes: u64,
    pub maximum: Duration,
    pub deadline_misses: u64,
}

impl Measurement {
    fn observe(&mut self, batch: BatchMeasurement) {
        self.maximum = self.maximum.max(batch.maximum);
        self.deadline_misses += batch.deadline_misses;
    }
}

pub(crate) fn unmeasured(render: &mut dyn FnMut(), iterations: usize, _: u32) -> BatchMeasurement {
    for _ in 0..iterations {
        render();
    }
    BatchMeasurement::default()
}

type Step = extern "C" fn(i32) -> i64;

/// Stops the probe's managed allocation pressure, even when an assertion fails.
struct Cleanup(Step);
impl Drop for Cleanup {
    fn drop(&mut self) {
        (self.0)(11);
    }
}

fn step_fn(runtime: &CoreClrRuntime, assembly: &Path) -> Step {
    // SAFETY: `Step` is an `[UnmanagedCallersOnly]` method with exactly this
    // signature, takes only plain values, and the shared runtime stays loaded.
    unsafe { runtime.get_function_pointer(assembly, PROBE, "Step") }.expect("Step must be resolvable")
}

pub(crate) fn dsp(
    runtime: &CoreClrRuntime,
    assembly: &Path,
    on_voice: bool,
    pressure: bool,
    batch: BatchHook,
) -> Measurement {
    let mut measurement = Measurement::default();
    // SAFETY: `Begin` is an `[UnmanagedCallersOnly]` method with exactly this
    // signature, takes only plain values, and the shared runtime stays loaded.
    let begin: extern "C" fn(u32, u8) -> u64 =
        unsafe { runtime.get_function_pointer(assembly, PROBE, "Begin") }.expect("Begin must be resolvable");
    let step = step_fn(runtime, assembly);
    let config = AudioMixerSettings {
        buffer_size: 512,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(64);
    let mut audio = AudioState::new(sender, &config);
    let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let clip = AudioClip::buffered(
        Arc::from([0.25; 16]),
        config.sample_rate,
        2,
        8,
        8.0 / f64::from(config.sample_rate),
    );
    let voice = audio
        .play(
            &clip,
            &AudioPlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    let mut engine = MixerEngine::new_from_config(&config);
    let mut world = World::new();
    world.insert_resource(audio.into_audio());
    world.insert_resource(mixer);
    let processors = AudioState::of(&world.resource::<Audio>()).processors().unwrap().clone();
    world.insert_resource(processors);
    let render = |engine: &mut MixerEngine, output: &mut [f32; 1024]| {
        for command in receiver.try_iter() {
            engine.apply_command(command).unwrap();
        }
        engine.render(output, 512, 2, config.sample_rate);
        engine.advance_clock(512);
    };
    enter_world(&mut world, |_| {
        let _cleanup = Cleanup(step);
        let mut baseline = [0.0; 1024];
        render(&mut engine, &mut baseline);
        assert!(baseline.iter().any(|sample| *sample != 0.0));
        for cycle in 0..8 {
            assert_ne!(begin(voice.raw(), u8::from(on_voice)), 0);
            assert_eq!(step(0), 0, "typed parameter setup");
            assert_eq!(step(5), 1, "factory survives forced GC");
            let mut output = [0.0; 1024];
            render(&mut engine, &mut output);
            assert_eq!(output, baseline.map(|sample| sample * 2.0));
            assert_eq!(step(1), 0);
            render(&mut engine, &mut output);
            assert_eq!(output, baseline);
            assert_eq!(step(2), 0);
            if pressure {
                assert_eq!(step(10), 0);
            }
            let observed = std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        let mut render_one = || {
                            render(&mut engine, &mut output);
                            assert_eq!(output, baseline.map(|sample| sample * 2.0));
                        };
                        unmeasured(&mut render_one, 32, config.sample_rate);
                        batch(&mut render_one, 512, config.sample_rate)
                    })
                    .join()
                    .expect("managed DSP on a native render thread")
            });
            if pressure {
                assert_eq!(step(11), 0);
            }
            let allocated = step(9);
            assert_eq!(allocated, 0, "normal managed processing allocates no bytes");
            measurement.allocated_bytes += allocated as u64;
            measurement.observe(observed);
            if cycle == 7 {
                assert_eq!(step(7), 0);
                render(&mut engine, &mut output);
                assert_eq!(output, [0.0; 1024]);
                assert_eq!(step(8), 1, "callback failure contained at the ABI");
            }
            assert_eq!(step(3), 0);
            assert_eq!(step(5), 1, "live effect retains unregistered factory");
            assert_eq!(step(4), 0);
            render(&mut engine, &mut output);
            assert_eq!(output, baseline);
            assert_eq!(step(6), 0, "retired callback waits for reclamation");
            engine.drain_reclaims();
            assert_eq!(step(6), 1);
            assert_eq!(step(5), 0, "reclamation releases the managed factory root");
        }
    })
    .expect("no world is bound");
    measurement
}

pub(crate) fn spatializer(runtime: &CoreClrRuntime, assembly: &Path, pressure: bool, batch: BatchHook) -> Measurement {
    let mut measurement = Measurement::default();
    // SAFETY: `BeginSpatial` is an `[UnmanagedCallersOnly]` method with exactly
    // this signature, takes no arguments, and the shared runtime stays loaded.
    let begin: extern "C" fn() -> u64 = unsafe { runtime.get_function_pointer(assembly, PROBE, "BeginSpatial") }
        .expect("BeginSpatial must be resolvable");
    let step = step_fn(runtime, assembly);
    let config = AudioMixerSettings {
        buffer_size: 512,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(64);
    let audio = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let mut world = World::new();
    world.insert_resource(audio.into_audio());
    let processors = AudioState::of(&world.resource::<Audio>()).processors().unwrap().clone();
    world.insert_resource(processors);
    let clip = AudioClip::buffered(
        Arc::from([0.25; 8]),
        config.sample_rate,
        1,
        8,
        8.0 / f64::from(config.sample_rate),
    );
    let options = AudioPlayOptions {
        looping: true,
        spatializer: Some(acacia_audio_spatial::AudioSpatializer::new("managed-live-gain")),
        placement: Some(acacia_audio::AudioPlacement::At3D([0.0, 0.0, 1.0].into())),
        ..Default::default()
    };
    let play = |world: &mut World| AudioState::of_mut(&mut world.resource_mut::<Audio>()).play(&clip, &options);
    enter_world(&mut world, |host| {
        let _cleanup = Cleanup(step);
        for _ in 0..8 {
            assert_ne!(begin(), 0);
            let voice = host.with_mut(play).unwrap();
            assert_eq!(step(3), 0);
            assert!(host.with_mut(play).is_err());
            assert_eq!(step(5), 1);
            for command in receiver.try_iter() {
                engine.apply_command(command).unwrap();
            }
            if pressure {
                assert_eq!(step(10), 0);
            }
            let observed = std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        let mut output = [0.0; 1024];
                        let mut render_one = || {
                            engine.render(&mut output, 512, 2, config.sample_rate);
                            engine.advance_clock(512);
                            assert_eq!(output, [0.75; 1024]);
                        };
                        unmeasured(&mut render_one, 32, config.sample_rate);
                        batch(&mut render_one, 64, config.sample_rate)
                    })
                    .join()
                    .expect("managed spatializer on a native render thread")
            });
            if pressure {
                assert_eq!(step(11), 0);
            }
            let allocated = step(9);
            assert_eq!(allocated, 0, "managed spatialization allocates no bytes");
            measurement.allocated_bytes += allocated as u64;
            measurement.observe(observed);
            assert!(step(12) > 0);
            host.with_mut(|world| {
                AudioState::of_mut(&mut world.resource_mut::<Audio>()).stop(voice, acacia_audio::AudioFade::IMMEDIATE)
            })
            .unwrap();
            for command in receiver.try_iter() {
                engine.apply_command(command).unwrap();
            }
            engine.render(&mut [0.0; 1024], 512, 2, config.sample_rate);
            assert_eq!(step(6), 0);
            let created = step(13);
            assert!(created > 0, "the voice created managed spatializers");
            engine.drain_reclaims();
            assert_eq!(step(6), created, "every renderer is reclaimed");
            assert_eq!(step(5), 0);
        }
    })
    .expect("no world is bound");
    measurement
}
