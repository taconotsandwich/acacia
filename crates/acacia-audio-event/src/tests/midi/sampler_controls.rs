use super::*;
use acacia_audio_mixer::midi::bank::MidiArticulation;
use acacia_audio_mixer::midi::bank::MidiBankOptions;
use acacia_audio_mixer::midi::bank::MidiKeyRange;
#[cfg(test)]
use acacia_audio_mixer::midi::bank::MidiSampleBank;
use acacia_audio_mixer::sampler::SamplerInternal;

#[test]
fn sustain_sostenuto_all_notes_off_and_all_sound_off_have_distinct_lifetimes() {
    let mut value = sampler(MidiArticulation::default());
    value.message(&[0x90, 60, 127, 0xb0, 64, 127, 0x80, 60, 0]);
    close(value.sample(0, 1.0)[0], 1.0);
    value.message(&[0xb0, 123, 0]);
    close(value.sample(0, 1.0)[0], 1.0);
    value.message(&[0xb0, 64, 0]);
    close(value.sample(0, 1.0)[0], 0.0);
    value.message(&[
        0x90, 60, 127, 0xb0, 66, 127, 0x80, 60, 0, 0x90, 61, 127, 0x80, 61, 0,
    ]);
    assert_eq!(value.engine.active(), 1);
    value.message(&[0xb0, 64, 127, 0xb0, 66, 0]);
    assert_eq!(value.engine.active(), 1);
    value.message(&[0xb0, 120, 0]);
    assert_eq!(value.engine.active(), 0);
    assert!(value.engine.channels[0].sustain);
}

#[test]
fn controller_reset_keeps_volume_pan_and_program_but_releases_sustained_notes() {
    let mut value = sampler(MidiArticulation::default());
    value.message(&[
        0x90, 60, 127, 0xb0, 7, 72, 0xb0, 10, 40, 0xb0, 11, 10, 0xb0, 64, 127, 0x80, 60, 0, 0xb0,
        0, 2, 0xc0, 7, 0xb0, 1, 100, 0xe0, 127, 127,
    ]);
    value.message(&[0xb0, 121, 0]);
    let channel = value.engine.channels[0];
    assert_eq!(
        (
            channel.volume,
            channel.pan,
            channel.expression,
            channel.modulation
        ),
        (72, 40, 127, 0)
    );
    assert_eq!(
        (
            channel.bank,
            channel.program,
            channel.pitch_bend,
            channel.rpn
        ),
        (256, 7, 8192, 16383)
    );
    assert!(!channel.sustain);
    assert_eq!(value.engine.active(), 0);
    value.message(&[0xb0, 121, 127]);
    let channel = value.engine.channels[0];
    assert_eq!(
        (channel.volume, channel.pan, channel.bank, channel.program),
        (100, 64, 256, 7)
    );
}

#[test]
fn pitch_bend_fine_tuning_and_rpn_selection_update_sounding_notes() {
    let mut value = sampler(MidiArticulation::default());
    value.message(&[
        0x90, 60, 127, 0xb0, 101, 0, 0xb0, 100, 0, 0xb0, 6, 12, 0xb0, 38, 50, 0xe0, 0, 0,
    ]);
    close(value.engine.channels[0].pitch_cents() as f32, -1250.0);
    value.message(&[0xb0, 100, 1, 0xb0, 6, 96, 0xb0, 38, 0, 0xe0, 0, 64]);
    close(value.engine.channels[0].pitch_cents() as f32, 50.0);
    value.message(&[0xb0, 99, 0, 0xb0, 6, 0]);
    close(value.engine.channels[0].pitch_cents() as f32, 50.0);
    value.message(&[0xb0, 100, 1, 0xb0, 97, 0]);
    assert_eq!(value.engine.channels[0].fine_tune, 12287);
    value.message(&[0xb0, 101, 127, 0xb0, 100, 127, 0xb0, 6, 0]);
    assert_eq!(value.engine.channels[0].fine_tune, 12287);
}

#[test]
fn bank_select_waits_for_program_change_and_coarse_tuning_selects_regions_before_playback() {
    let mut first = bank(vec![region()], MidiArticulation::default()).instruments()[0].clone();
    first.regions[0].keys = MidiKeyRange { low: 60, high: 60 };
    let mut second = first.clone();
    second.bank = 130;
    second.program = 3;
    second.regions[0].keys = MidiKeyRange { low: 72, high: 72 };
    let bank = MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        vec![AudioClip::buffered(vec![1.0].into(), 100, 1, 1, 0.01)],
        vec![first, second],
        MidiBankOptions::default(),
    )
    .unwrap();
    let mut value = Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        bank,
        None,
        100,
        MidiSamplerOptions {
            max_voices: 4,
            device_id: 0,
            ..Default::default()
        },
    )
    .unwrap();
    value.message(&[0xb0, 0, 1, 0xb0, 32, 2, 0x90, 60, 127]);
    assert_eq!(value.engine.slots[0].note.as_ref().unwrap().instrument, 0);
    value.message(&[
        0xc0, 3, 0xb0, 101, 0, 0xb0, 100, 2, 0xb0, 6, 76, 0x90, 60, 127,
    ]);
    let note = value
        .engine
        .slots
        .iter()
        .filter_map(|slot| slot.note.as_ref())
        .find(|note| note.instrument == 1)
        .unwrap();
    assert_eq!((note.key, note.effective_key), (60, 72));
    value.message(&[0x80, 60, 0]);
    assert_eq!(value.engine.active(), 0);
}

#[test]
fn priority_protects_drum_channel_and_dynamic_allocation_can_steal_it() {
    let base = bank(vec![region()], MidiArticulation::default());
    let melodic = base.instruments()[0].clone();
    let mut drums = melodic.clone();
    drums.drums = true;
    let bank = MidiSampleBank::new(
        &acacia_audio_core::AudioMemory::default(),
        base.samples().to_vec(),
        vec![melodic, drums],
        MidiBankOptions::default(),
    )
    .unwrap();
    let mut value = Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        bank,
        None,
        100,
        MidiSamplerOptions {
            max_voices: 1,
            device_id: 3,
            ..Default::default()
        },
    )
    .unwrap();
    value.message(&[0x99, 60, 127, 0x90, 61, 127]);
    assert_eq!(value.engine.slots[0].note.as_ref().unwrap().channel, 9);
    assert_eq!(value.engine.counters.dropped, 1);
    value.message(&[0xf0, 0x7e, 2, 0x0a, 3, 0xf7]);
    assert!(value.engine.static_priority);
    value.message(&[0xf0, 0x7e, 3, 0x0a, 3, 0xf7, 0x90, 61, 127]);
    assert_eq!(value.engine.slots[0].note.as_ref().unwrap().channel, 0);
    assert_eq!(value.engine.counters.stolen, 1);
    value.message(&[0xf0, 0x7e, 127, 9, 1, 0xf7]);
    assert!(value.engine.static_priority);
    assert_eq!(value.engine.active(), 0);
}

#[test]
fn repeated_notes_key_groups_and_layers_obey_exclusivity_without_killing_new_layers() {
    let base = bank(vec![region(), region()], MidiArticulation::default());
    let mut value = Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        base,
        None,
        100,
        MidiSamplerOptions {
            max_voices: 4,
            device_id: 0,
            ..Default::default()
        },
    )
    .unwrap();
    value.message(&[0x90, 60, 127]);
    assert_eq!(value.engine.active(), 2);
    value.message(&[0x90, 60, 127]);
    assert_eq!(value.engine.active(), 2);
    value.message(&[0x90, 61, 127]);
    assert_eq!(value.engine.active(), 4);
    let mut open = region();
    open.self_non_exclusive = true;
    open.key_group = 1;
    let mut value = Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        bank(vec![open], MidiArticulation::default()),
        None,
        100,
        MidiSamplerOptions {
            max_voices: 4,
            device_id: 0,
            ..Default::default()
        },
    )
    .unwrap();
    value.message(&[0x90, 60, 127, 0x90, 61, 127]);
    assert_eq!(value.engine.active(), 1);
    let mut open = region();
    open.self_non_exclusive = true;
    let mut value = Sampler::new(
        &acacia_audio_core::AudioMemory::default(),
        bank(vec![open], MidiArticulation::default()),
        None,
        100,
        MidiSamplerOptions {
            max_voices: 4,
            device_id: 0,
            ..Default::default()
        },
    )
    .unwrap();
    value.message(&[0x90, 60, 127, 0x90, 60, 127]);
    assert_eq!(value.engine.active(), 2);
    value.message(&[0x90, 60, 0]);
    assert_eq!(value.engine.active(), 0);
}

#[test]
fn fragmented_universal_master_volume_is_applied_without_resetting_notes() {
    let mut value = sampler(MidiArticulation::default());
    value.message(&[0x90, 60, 127, 0xf0, 0x7f, 127, 4]);
    value.message(&[0xf8, 1, 0, 64, 0xf7]);
    close(value.sample(0, 1.0)[0], 8192.0 / 16383.0);
    assert_eq!(value.engine.active(), 1);
}
