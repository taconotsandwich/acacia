use super::*;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::mixer::state::delivery::MixerDeliveryInternal;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_audio_voice::voice::oscillator::OscillatorOptions;
use acacia_ecs::world::World;
use acacia_scripting_core::ffi::world_ptr::enter_world;

const MASTER: u32 = 0;
const EXPONENTIAL: u8 = 1;
const BLOCK: usize = 64;
/// The window has arrived, or let go, by the end of its first 32-frame hop.
const SETTLED_SAMPLES: usize = 128;

/// A full-scale voice sits 12 dB over a -12 dB window, and a ratio of four
/// holds 9 dB of that.
fn held_gain() -> f32 {
    10.0_f32.powf(-9.0 / 20.0)
}

struct Session {
    world: World,
    mixer: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

impl Session {
    fn new() -> Self {
        let config = AudioConfig {
            buffer_size: 1024,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(64);
        let mut mixer = MixerEngine::new_from_config(&config);
        let mut audio = AudioState::new(sender, &config);
        mixer.clock = audio.clock_handle();
        audio
            .play_oscillator(
                OscillatorOptions {
                    frequency: 300.0,
                    ..Default::default()
                },
                &PlayOptions {
                    volume: 1.0,
                    ..Default::default()
                },
            )
            .unwrap();
        let mut world = World::new();
        world.insert_resource(audio);
        Self {
            world,
            mixer,
            receiver,
        }
    }

    fn set_hdr(&mut self, bus: u32, enabled: u8, release_mode: u8) -> StatusCode {
        enter_world(&mut self.world, |_| {
            acacia_audio_mix_set_bus_hdr(bus, enabled, -12.0, 4.0, 0.0, 0.0, release_mode)
        })
        .expect("no world is bound")
    }

    fn render(&mut self, frames: usize) -> Vec<f32> {
        let mut output = Vec::with_capacity(frames * 2);
        while output.len() < frames * 2 {
            while let Ok(command) = self.receiver.try_recv() {
                self.mixer.apply_command(command).unwrap();
            }
            self.mixer.prepare_delivery_render(BLOCK).unwrap();
            let mut chunk = vec![0.0; BLOCK * 2];
            self.mixer.render(&mut chunk, BLOCK, 2, 48_000);
            self.mixer.advance_clock(BLOCK as u64);
            output.extend_from_slice(&chunk);
        }
        output
    }
}

fn assert_gain(actual: &[f32], open: &[f32], gain: f32) {
    assert_eq!(actual.len(), open.len());
    assert!(open.iter().any(|sample| sample.abs() > 0.01));
    for (index, (actual, open)) in actual.iter().zip(open).enumerate() {
        let expected = open * gain;
        assert!(
            (actual - expected).abs() <= 1e-5,
            "sample {index}: {actual} against {expected}"
        );
    }
}

#[test]
fn a_window_set_through_the_abi_reads_back_as_rendered_gain() {
    let open = Session::new().render(1_024);
    let mut session = Session::new();

    assert_eq!(session.set_hdr(MASTER, 1, EXPONENTIAL), StatusCode::Ok);
    let windowed = session.render(512);
    assert_gain(
        &windowed[SETTLED_SAMPLES..],
        &open[SETTLED_SAMPLES..1_024],
        held_gain(),
    );

    // A refused window leaves the one in place.
    assert_ne!(session.set_hdr(MASTER, 1, 2), StatusCode::Ok);
    assert_ne!(session.set_hdr(u32::MAX, 1, EXPONENTIAL), StatusCode::Ok);
    let kept = session.render(256);
    assert_gain(&kept, &open[1_024..1_536], held_gain());

    // Enabled zero clears the window, and its other values are not read.
    assert_eq!(session.set_hdr(MASTER, 0, u8::MAX), StatusCode::Ok);
    let cleared = session.render(256);
    assert_gain(&cleared[SETTLED_SAMPLES..], &open[1_664..2_048], 1.0);
}
