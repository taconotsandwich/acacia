use crate::*;
use std::sync::Arc;

struct Harness {
    audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}
impl Harness {
    fn new(capacity: usize) -> Self {
        let config = AudioConfig {
            sample_rate: 1_000,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(capacity);
        let audio = AudioState::new(sender, &config);
        let mixer = AudioMixer::new(&audio, &config).unwrap();
        let mut engine = MixerEngine::new_from_config(&config);
        engine.clock = audio.clock_handle();
        Self {
            audio,
            mixer,
            engine,
            receiver,
        }
    }
    fn drain(&mut self) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }
    fn play(&mut self) {
        let clip = AudioClip::buffered(Arc::from([1.0; 4]), 1_000, 1, 4, 0.004);
        self.audio
            .play(
                &clip,
                &PlayOptions {
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        self.drain();
    }
    fn render(&mut self, frames: usize) -> Vec<f32> {
        self.drain();
        let mut output = vec![0.0; frames];
        self.engine.render(&mut output, frames, 1, 1_000);
        self.engine.advance_clock(frames as u64);
        output
    }
}

fn snapshot(name: &str, db: f32, fade: f32) -> SnapshotData {
    SnapshotData {
        name: name.into(),
        priority: 1,
        bus_volumes: vec![("Master".into(), db)],
        effect_params: Vec::new(),
        fade_in_seconds: fade,
        fade_out_seconds: fade,
    }
}

#[test]
fn snapshot_fade_continues_on_the_audio_clock_and_preserves_base_volume() {
    let mut h = Harness::new(32);
    h.play();
    h.mixer.set_bus_volume(BusId(0), 0.5, Fade::NONE).unwrap();
    h.mixer
        .activate_snapshot(&snapshot("underwater", -12.0, 1.0))
        .unwrap();
    h.mixer.update_snapshots().unwrap();
    let output = h.render(1_001);
    assert!((output[0] - 0.5).abs() < 1e-6);
    assert!((output[500] - 0.5 * 10.0_f32.powf(-6.0 / 20.0)).abs() < 1e-6);
    assert!((output[1_000] - 0.5 * 10.0_f32.powf(-12.0 / 20.0)).abs() < 1e-6);
    assert_eq!(h.mixer.bus(BusId(0)).unwrap().volume, 0.5);
    h.mixer.deactivate_snapshot("underwater").unwrap();
    h.mixer.update_snapshots().unwrap();
    let output = h.render(1_001);
    assert!((output[1_000] - 0.5).abs() < 1e-6);
}

#[test]
fn highest_priority_snapshot_wins_and_removing_it_restores_the_lower_one() {
    let mut h = Harness::new(32);
    h.play();
    h.mixer
        .activate_snapshot(&snapshot("low", -6.0, 0.0))
        .unwrap();
    let mut high = snapshot("high", -12.0, 0.0);
    high.priority = 2;
    h.mixer.activate_snapshot(&high).unwrap();
    h.mixer.update_snapshots().unwrap();
    assert!((h.render(1)[0] - 10.0_f32.powf(-12.0 / 20.0)).abs() < 1e-6);
    h.mixer.deactivate_snapshot("high").unwrap();
    h.mixer.update_snapshots().unwrap();
    assert!((h.render(1)[0] - 10.0_f32.powf(-6.0 / 20.0)).abs() < 1e-6);
}

#[test]
fn snapshot_effect_overrides_restore_the_latest_base_parameter() {
    let mut h = Harness::new(32);
    h.mixer
        .set_effect(BusId(0), 0, Some(&DspEffectConfig::Gain { gain_db: 0.0 }))
        .unwrap();
    h.drain();
    let mut snapshot = snapshot("filtered", 0.0, 0.0);
    snapshot.effect_params.push(("Master".into(), 0, 0, -12.0));
    h.mixer.activate_snapshot(&snapshot).unwrap();
    h.mixer.update_snapshots().unwrap();
    h.drain();
    assert_eq!(effect_value(&h), -12.0);
    h.mixer
        .set_effect_param(
            crate::EffectSlot {
                bus: BusId(0),
                slot: 0,
            },
            0,
            -3.0,
        )
        .unwrap();
    h.drain();
    assert_eq!(effect_value(&h), -12.0);
    assert_eq!(
        h.mixer.bus(BusId(0)).unwrap().effects[0]
            .as_ref()
            .unwrap()
            .values[0],
        -3.0
    );
    h.mixer.deactivate_snapshot("filtered").unwrap();
    h.mixer.update_snapshots().unwrap();
    h.drain();
    assert_eq!(effect_value(&h), -3.0);
}

fn effect_value(h: &Harness) -> f32 {
    h.engine.graph.buses[0].effects.slots[0]
        .as_ref()
        .unwrap()
        .param(0)
        .unwrap()
}

#[test]
fn snapshot_retries_full_queue_and_callback_has_no_memory_operations() {
    let mut h = Harness::new(1);
    h.play();
    h.mixer.set_bus_volume(BusId(0), 0.5, Fade::NONE).unwrap();
    h.mixer
        .activate_snapshot(&snapshot("quiet", -6.0, 0.5))
        .unwrap();
    assert!(matches!(
        h.mixer.update_snapshots(),
        Err(AudioError::CommandQueueFull)
    ));
    h.drain();
    h.mixer.update_snapshots().unwrap();
    let command = h.receiver.recv().unwrap();
    let operations = crate::test_allocation::measure_memory_operations(|| {
        h.engine.apply_command(command).unwrap();
        h.engine.render(&mut [0.0; 512], 512, 1, 1_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(h.engine.graph.buses[0].snapshot.to_db, -6.0);
}
