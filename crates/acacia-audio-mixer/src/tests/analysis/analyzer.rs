use crate::mixer::state::MixerEngineInternal;
use acacia_audio_core::engine::RawId as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use crate::config::{AudioBusConfig, AudioMixerSettings};
use crate::mixer::MixerEngine;
use crate::{AudioCommand, VoiceStart};
use acacia_audio_analysis::{AudioAnalyzer, MAX_BUS_ANALYZERS};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::{AudioBusId, AudioVoiceId, RenderLimits};
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

#[derive(Default)]
struct Seen {
    blocks: AtomicUsize,
    samples: AtomicUsize,
    channels: AtomicUsize,
    sample_rate: AtomicU32,
    start_sample: AtomicU64,
    peak: AtomicU32,
    resets: AtomicUsize,
}

impl Seen {
    fn blocks(&self) -> usize {
        self.blocks.load(Ordering::Relaxed)
    }

    fn peak(&self) -> f32 {
        f32::from_bits(self.peak.load(Ordering::Relaxed))
    }
}

struct Probe(Arc<Seen>);

impl AudioAnalyzer for Probe {
    fn analyze(&mut self, samples: &[f32], channels: usize, sample_rate: u32, start_sample: u64) {
        let seen = &self.0;
        seen.blocks.fetch_add(1, Ordering::Relaxed);
        seen.samples.store(samples.len(), Ordering::Relaxed);
        seen.channels.store(channels, Ordering::Relaxed);
        seen.sample_rate.store(sample_rate, Ordering::Relaxed);
        seen.start_sample.store(start_sample, Ordering::Relaxed);
        let peak = samples.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        seen.peak.store(peak.to_bits(), Ordering::Relaxed);
    }

    fn reset(&mut self) {
        self.0.resets.fetch_add(1, Ordering::Relaxed);
    }

    fn name(&self) -> &'static str {
        "probe"
    }
}

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        sample_rate: 1000,
        buffer_size: 4,
        buses: vec![AudioBusConfig {
            name: "A".into(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn engine() -> MixerEngine {
    let mut engine = MixerEngine::new_from_config(&config());
    engine.prepare_render(RenderLimits::new(4, 1), 1000).unwrap();
    engine
}

fn install(engine: &mut MixerEngine, bus: AudioBusId, slot: usize) -> Arc<Seen> {
    let seen = Arc::new(Seen::default());
    engine
        .apply_command(AudioCommand::SetBusAnalyzer {
            bus,
            slot,
            analyzer: Some(Box::new(Probe(Arc::clone(&seen)))),
        })
        .unwrap();
    seen
}

fn play_ones(engine: &mut MixerEngine, bus: AudioBusId) {
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([1.0; 16]),
            clip_sample_rate: 1000,
            clip_channels: 1,
            start: VoiceStart {
                bus,
                ..Default::default()
            },
        })
        .unwrap();
}

#[test]
fn analyzers_see_the_post_fader_block_and_retire_without_callback_frees() {
    let mut engine = engine();
    play_ones(&mut engine, AudioBusId::from_raw(1));
    engine
        .apply_command(AudioCommand::SetBusVolume {
            bus: AudioBusId::from_raw(1),
            volume: 0.5,
            fade: AudioFade::IMMEDIATE,
        })
        .unwrap();
    let seen = Arc::new(Seen::default());
    let probe: Box<dyn AudioAnalyzer> = Box::new(Probe(Arc::clone(&seen)));
    let mut output = [0.0; 4];
    let operations = measure_memory_operations(|| {
        engine
            .apply_command(AudioCommand::SetBusAnalyzer {
                bus: AudioBusId::from_raw(1),
                slot: 0,
                analyzer: Some(probe),
            })
            .unwrap();
        engine.render(&mut output, 4, 1, 1000);
        engine
            .apply_command(AudioCommand::SetBusAnalyzer {
                bus: AudioBusId::from_raw(1),
                slot: 0,
                analyzer: None,
            })
            .unwrap();
    });
    assert_eq!(operations, MemoryOperations::default());
    assert_eq!(engine.drain_reclaims(), 1);
    assert_eq!(seen.blocks(), 1);
    assert_eq!(seen.samples.load(Ordering::Relaxed), 4);
    assert_eq!(seen.channels.load(Ordering::Relaxed), 1);
    assert_eq!(seen.sample_rate.load(Ordering::Relaxed), 1000);
    assert_eq!(seen.start_sample.load(Ordering::Relaxed), 0);
    assert_eq!(seen.peak(), 0.5, "the fader is applied before the tap");
    assert_eq!(output, [0.5; 4]);
    engine.render(&mut output, 4, 1, 1000);
    assert_eq!(seen.blocks(), 1, "a cleared slot analyzes nothing");
}

#[test]
fn every_slot_sees_every_block_and_the_clock_moves_with_it() {
    let mut engine = engine();
    let first = install(&mut engine, AudioBusId::from_raw(1), 0);
    let second = install(&mut engine, AudioBusId::from_raw(1), MAX_BUS_ANALYZERS - 1);
    let mut output = [0.0; 4];
    engine.render(&mut output, 4, 1, 1000);
    engine.advance_clock(4);
    engine.render(&mut output, 4, 1, 1000);
    assert_eq!(first.blocks(), 2);
    assert_eq!(second.blocks(), 2);
    assert_eq!(first.start_sample.load(Ordering::Relaxed), 4);
    assert_eq!(second.start_sample.load(Ordering::Relaxed), 4);
    assert_eq!(engine.drain_reclaims(), 0);
}

#[test]
fn a_paused_bus_feeds_its_analyzers_silence() {
    let mut engine = engine();
    play_ones(&mut engine, AudioBusId::from_raw(1));
    let seen = install(&mut engine, AudioBusId::from_raw(1), 1);
    engine
        .apply_command(AudioCommand::SetBusPause {
            bus_id: AudioBusId::from_raw(1),
            paused: true,
        })
        .unwrap();
    let mut output = [0.0; 4];
    engine.render(&mut output, 4, 1, 1000);
    assert_eq!(seen.blocks(), 1);
    assert_eq!(seen.samples.load(Ordering::Relaxed), 4);
    assert_eq!(seen.peak(), 0.0);
}

#[test]
fn an_unknown_bus_or_slot_retires_the_analyzer_at_once() {
    let mut engine = engine();
    let seen = install(&mut engine, AudioBusId::from_raw(1), MAX_BUS_ANALYZERS);
    assert_eq!(engine.drain_reclaims(), 1);
    install(&mut engine, AudioBusId::from_raw(9), 0);
    assert_eq!(engine.drain_reclaims(), 1);
    let mut output = [0.0; 4];
    engine.render(&mut output, 4, 1, 1000);
    assert_eq!(seen.blocks(), 0);
    assert_eq!(engine.drain_reclaims(), 0);
}

#[test]
fn replacing_retires_the_old_analyzer_and_a_graph_reset_resets_in_place() {
    let mut engine = engine();
    let first = install(&mut engine, AudioBusId::from_raw(1), 0);
    let second = install(&mut engine, AudioBusId::from_raw(1), 0);
    assert_eq!(engine.drain_reclaims(), 1);
    engine.reset_runtime_generation();
    assert_eq!(first.resets.load(Ordering::Relaxed), 0);
    assert_eq!(second.resets.load(Ordering::Relaxed), 1);
    let mut output = [0.0; 4];
    engine.render(&mut output, 4, 1, 1000);
    assert_eq!(second.blocks(), 1);
    assert_eq!(first.blocks(), 0);
    assert_eq!(engine.drain_reclaims(), 0);
}
