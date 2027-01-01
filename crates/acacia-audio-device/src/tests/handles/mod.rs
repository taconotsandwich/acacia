//! What a script gets from the sound handles: the calls engine code makes with
//! the id, and an error where the handle names nothing.

use acacia_audio_core::engine::AudioClipInternal;
use std::sync::Arc;

use acacia_audio_clock::{AudioFade, AudioSendTap};
use acacia_audio_core::{AudioBusId, AudioClip, AudioError};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::{AudioBusConfig, AudioMixerSettings, AudioSendConfig, AudioVcaConfig};
use acacia_audio_mixer::mixer::state::{MixerEngine, MixerEngineInternal as _};
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal;
use acacia_audio_mixer_control::test_effect::TypedEffect;
use acacia_core::Entity;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::ScriptCtx;

use super::{AudioAutomationScriptExt, AudioBankScriptExt, AudioEffectScriptExt, AudioMixerScriptExt, AudioVoice};
use crate::{Audio, AudioMixer, AudioState};

mod automation;
mod bank;
mod bus;
mod effect;
mod mixer;
mod voice;

/// A world with an `Audio` and an `AudioMixer`, and the engine that renders
/// what they send.
struct Rig {
    harness: ScriptHarness,
    node: Entity,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

impl Rig {
    fn new() -> Self {
        let bus = |name: &str| AudioBusConfig {
            name: name.into(),
            ..Default::default()
        };
        let config = AudioMixerSettings {
            buses: vec![
                AudioBusConfig {
                    vca: Some("Band".into()),
                    ..bus("Music")
                },
                AudioBusConfig {
                    parent: Some("Music".into()),
                    ..bus("Drums")
                },
                bus("Hall"),
            ],
            vcas: vec![AudioVcaConfig {
                name: "Band".into(),
                volume_db: 0.0,
            }],
            sends: vec![AudioSendConfig {
                source: "Drums".into(),
                target: "Hall".into(),
                level: 0.25,
                tap: AudioSendTap::PreFader,
            }],
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(256);
        let audio = AudioState::new(sender, &config);
        let mut engine = MixerEngine::new_from_config(&config);
        let mut parts = audio.mixer_parts();
        parts.resources = Some(engine.render_resources().unwrap());
        let mixer = AudioMixer::new(parts, &config).unwrap();
        engine.clock = audio.clock_handle();
        let mut harness = ScriptHarness::new();
        harness.insert_resource(audio.into_audio());
        harness.insert_resource(mixer);
        let node = harness.spawn();
        Self {
            harness,
            node,
            engine,
            receiver,
        }
    }

    fn ctx<R>(&mut self, script: impl FnOnce(&mut ScriptCtx<'_>) -> R) -> R {
        self.harness.ctx(self.node, script)
    }

    /// Start a looping clip the way a script does.
    fn play(&mut self) -> AudioVoice {
        self.ctx(|ctx| {
            let clip = AudioClip::buffered(Arc::from([0.5; 4_800]), 48_000, 1, 4_800, 0.1);
            let options = AudioPlayOptions {
                looping: true,
                ..Default::default()
            };
            ctx.resource_mut::<Audio>().unwrap().play(&clip, &options).unwrap()
        })
    }

    /// Hand the engine what was sent and render `frames`.
    fn render(&mut self, frames: usize) {
        for command in self.receiver.try_iter() {
            self.engine.apply_command(command).unwrap();
        }
        let mut out = vec![0.0; frames * 2];
        self.engine.render(&mut out, frames, 2, 48_000);
        self.engine.clock_handle().advance(frames as u64);
    }
}

/// A script world without audio.
fn without_audio(script: impl FnOnce(&mut ScriptCtx<'_>)) {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.ctx(node, script);
}
