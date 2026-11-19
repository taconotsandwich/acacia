use super::*;
use acacia_audio::{
    AudioClip, AudioConfig, AudioMixer, AudioState, PlayOptions, testing::MixerEngine,
};
use acacia_script_cs::ffi::world_ptr::enter_world;
use std::{sync::Arc, time::Instant};

const PROBE: &str = "ScriptTestAssembly.AudioProcessorProbe, ScriptTestAssembly";

type Step = extern "C" fn(i32) -> i64;

/// Stops the probe's managed allocation pressure, even when an assertion fails.
struct Cleanup(Step);
impl Drop for Cleanup {
    fn drop(&mut self) {
        (self.0)(11);
    }
}

fn step_fn(assembly: &Path) -> Step {
    // SAFETY: `Step` is an `[UnmanagedCallersOnly]` method with exactly this
    // signature, takes only plain values, and the shared runtime stays loaded.
    unsafe {
        shared_host()
            .runtime()
            .get_function_pointer(assembly, PROBE, "Step")
    }
    .expect("Step must be resolvable")
}

#[test]
fn managed_audio_processors_render_in_the_native_world_under_gc_pressure() {
    let (assembly, _) = build_and_get_paths();
    let _serial = serial();
    // SAFETY: `Begin` is an `[UnmanagedCallersOnly]` method with exactly this
    // signature, takes only plain values, and the shared runtime stays loaded.
    let begin: extern "C" fn(u32, u8) -> u64 = unsafe {
        shared_host()
            .runtime()
            .get_function_pointer(&assembly, PROBE, "Begin")
    }
    .expect("Begin must be resolvable");
    let step = step_fn(&assembly);
    for on_voice in [false, true] {
        let config = AudioConfig {
            buffer_size: 512,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(64);
        let mut audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(&audio, &config).unwrap();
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
                &PlayOptions {
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        let mut world = World::new();
        world.insert_resource(audio);
        world.insert_resource(mixer);
        let processors = world.resource::<AudioState>().processors().unwrap().clone();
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
                assert_ne!(begin(voice.0, u8::from(on_voice)), 0);
                assert_eq!(step(0), 0, "typed parameter setup");
                assert_eq!(step(5), 1, "factory survives forced GC");
                let mut output = [0.0; 1024];
                render(&mut engine, &mut output);
                assert_eq!(output, baseline.map(|sample| sample * 2.0));
                assert_eq!(step(1), 0);
                render(&mut engine, &mut output);
                assert_eq!(output, baseline);
                assert_eq!(step(2), 0);
                assert_eq!(step(10), 0);
                let (average, maximum) = std::thread::scope(|scope| {
                    scope
                        .spawn(|| {
                            let mut maximum = 0;
                            let mut total = 0;
                            for _ in 0..512 {
                                let block = Instant::now();
                                render(&mut engine, &mut output);
                                let elapsed = block.elapsed().as_micros();
                                total += elapsed;
                                maximum = maximum.max(elapsed);
                                assert_eq!(output, baseline.map(|sample| sample * 2.0));
                            }
                            (total / 512, maximum)
                        })
                        .join()
                        .expect("managed DSP on a native render thread")
                });
                assert_eq!(step(11), 0);
                assert_eq!(step(9), 0, "normal managed processing allocates no bytes");
                eprintln!(
                    "managed DSP voice={on_voice} cycle={cycle}: 512-frame average={average}us max={maximum}us budget={}us under concurrent managed allocations/GC",
                    512_000_000 / config.sample_rate
                );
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
                assert_eq!(
                    step(5),
                    0,
                    "reclamation releases the managed factory root"
                );
            }
        })
        .expect("no world is bound");
    }
}

#[test]
fn managed_spatializer_survives_unregister_until_the_voice_is_reclaimed() {
    let (assembly, _) = build_and_get_paths();
    let _serial = serial();
    // SAFETY: `BeginSpatial` is an `[UnmanagedCallersOnly]` method with exactly
    // this signature, takes no arguments, and the shared runtime stays loaded.
    let begin: extern "C" fn() -> u64 = unsafe {
        shared_host()
            .runtime()
            .get_function_pointer(&assembly, PROBE, "BeginSpatial")
    }
    .expect("BeginSpatial must be resolvable");
    let step = step_fn(&assembly);
    let config = AudioConfig {
        buffer_size: 512,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(64);
    let audio = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let mut world = World::new();
    world.insert_resource(audio);
    let processors = world.resource::<AudioState>().processors().unwrap().clone();
    world.insert_resource(processors);
    let clip = AudioClip::buffered(
        Arc::from([0.25; 8]),
        config.sample_rate,
        1,
        8,
        8.0 / f64::from(config.sample_rate),
    );
    let options = PlayOptions {
        looping: true,
        spatializer: Some("managed-live-gain".into()),
        placement: Some(acacia_audio::Placement::At3D([0.0, 0.0, 1.0].into())),
        ..Default::default()
    };
    let play = |world: &mut World| world.resource_mut::<AudioState>().play(&clip, &options);
    enter_world(&mut world, |host| {
        let _cleanup = Cleanup(step);
        for cycle in 0..8 {
            assert_ne!(begin(), 0);
            let voice = host.with_mut(play).unwrap();
            assert_eq!(step(3), 0);
            assert!(host.with_mut(play).is_err());
            assert_eq!(step(5), 1);
            for command in receiver.try_iter() {
                engine.apply_command(command).unwrap();
            }
            assert_eq!(step(10), 0);
            let (average, maximum) = std::thread::scope(|scope| {
                scope
                    .spawn(|| {
                        let mut output = [0.0; 1024];
                        let mut total = 0;
                        let mut maximum = 0;
                        for _ in 0..64 {
                            let block = Instant::now();
                            engine.render(&mut output, 512, 2, config.sample_rate);
                            engine.advance_clock(512);
                            let elapsed = block.elapsed().as_micros();
                            total += elapsed;
                            maximum = maximum.max(elapsed);
                            assert_eq!(output, [0.75; 1024]);
                        }
                        (total / 64, maximum)
                    })
                    .join()
                    .expect("managed spatializer on a native render thread")
            });
            assert_eq!(step(11), 0);
            eprintln!(
                "managed spatializer cycle={cycle}: 512-frame average={average}us max={maximum}us budget={}us under concurrent managed allocations/GC",
                512_000_000 / config.sample_rate
            );
            assert!(step(12) > 0);
            host
                .with_mut(|world| {
                    world
                        .resource_mut::<AudioState>()
                        .stop(voice, acacia_audio::Fade::NONE)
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
}
