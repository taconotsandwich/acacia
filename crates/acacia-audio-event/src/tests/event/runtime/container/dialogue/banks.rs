use super::*;
use acacia_audio_bank::AudioBank;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AssetReferences;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_device::AudioBankAsset;
use acacia_audio_device::AudioBanks;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;

/// A bank holding one line and its clip, and the line's reference: its imported
/// id or its name in the bank.
fn line_bank(banks: &AudioBanks, name: &str, amplitude: f32, imported: bool) -> (AudioBank, String) {
    let bank = banks.create(name).unwrap();
    let clip = AudioClip::buffered(vec![amplitude; 4_800].into(), 48_000, 1, 4_800, 0.1);
    banks
        .insert(bank, "clip", AudioBankAsset::Clip(AssetId::new(), Arc::new(clip)))
        .unwrap();
    let event = definition(Instrument::Single {
        clip: banks.asset_reference(bank, "clip").unwrap(),
    });
    let id = AssetId::new();
    banks
        .insert(bank, "line", AudioBankAsset::Event(id, Arc::new(event.into())))
        .unwrap();
    let reference = if imported {
        id.to_string()
    } else {
        banks.asset_reference(bank, "line").unwrap()
    };
    (bank, reference)
}

/// Lines in three banks: one for the hero, one for the villain, one for neither.
fn banked(banks: &AudioBanks, imported: bool) -> ([AudioBank; 3], AudioEventDefinition) {
    let (hero, hero_line) = line_bank(banks, "hero", 0.5, imported);
    let (villain, villain_line) = line_bank(banks, "villain", 0.25, imported);
    let (fallback, fallback_line) = line_bank(banks, "fallback", 0.125, imported);
    let event = speaking(lines(
        vec![
            entry("hero", "calm", &hero_line),
            entry("villain", "calm", &villain_line),
        ],
        Some(&fallback_line),
    ));
    let references: Vec<&str> = event.asset_references().collect();
    for line in [&hero_line, &villain_line, &fallback_line] {
        assert!(references.contains(&line.as_str()), "{line}");
    }
    ([hero, villain, fallback], event)
}

#[test]
fn a_start_retains_the_bank_of_every_entry_and_the_fallback() {
    for imported in [false, true] {
        let mut h = Harness::new(256);
        let banks = h.audio.banks().clone();
        let (lines, event) = banked(&banks, imported);
        let root = begin(&mut h, event);
        for bank in lines {
            assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
            banks.unload(bank).unwrap();
            assert!(banks.info(bank).unwrap().unloading);
        }
        h.tick();
        level(&h.render(64), 0.5);

        h.events.stop(root, AudioFade::IMMEDIATE).unwrap();
        wait_for_stop(&mut h, root);
        for bank in lines {
            assert!(banks.info(bank).is_err());
        }
    }
}

#[test]
fn a_dialogue_in_a_bank_closes_over_every_entry_and_the_fallback() {
    let h = Harness::new(64);
    let banks = h.audio.banks().clone();
    let (lines, event) = banked(&banks, true);
    let home = banks.create("dialogue").unwrap();
    banks
        .insert(
            home,
            "dialogue",
            AudioBankAsset::Event(AssetId::new(), Arc::new(event.into())),
        )
        .unwrap();
    let reference = banks.asset_reference(home, "dialogue").unwrap();
    let leases = banks.retain_references([reference.as_str()], &[]).unwrap();
    for bank in lines.into_iter().chain([home]) {
        assert!(leases.iter().any(|lease| lease.bank() == bank));
        assert_eq!(banks.info(bank).unwrap().residency_leases, 1);
    }
}
