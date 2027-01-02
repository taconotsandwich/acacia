use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::engine::AudioClipInternal;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;
use acacia_audio_core::AudioClip;
use acacia_audio_device::{Audio, AudioBankAsset, AudioState};
use acacia_audio_event_model::{schema::AudioLanguageVariant, schema::AudioLanguageVariantsDefinition};

fn set(language: &[u8]) -> StatusCode {
    // SAFETY: `language` is a live slice of `len` readable bytes.
    unsafe { acacia_audio_delivery_set_language(language.as_ptr(), language.len() as i32) }
}

#[test]
fn set_language_selects_a_language_and_reports_each_refusal() {
    let (sender, _receiver) = crossbeam_channel::bounded(4);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(
        AudioState::new(sender, &acacia_audio_mixer::config::AudioMixerSettings::default()).into_audio(),
    );

    enter_world(&mut world, |scope| {
        assert_eq!(set(b"de"), StatusCode::Ok);
        assert_eq!(
            scope
                .with_mut(|world| AudioState::of(&world.resource::<Audio>()).language())
                .as_deref(),
            Some("de")
        );
        // SAFETY: a null pointer with a nonzero length is refused before
        // anything is read.
        let null = unsafe { acacia_audio_delivery_set_language(std::ptr::null(), 2) };
        assert_eq!(null, StatusCode::InvalidArgument);
        assert_eq!(set(b"\xff\xff"), StatusCode::InvalidArgument);
        assert_eq!(set(b""), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");

    let banks = AudioState::of(&world.resource::<Audio>()).banks().clone();
    let bank = banks.create("documents").unwrap();
    let clip = AudioClip::buffered(vec![0.5; 16].into(), 48_000, 1, 16, 16.0 / 48_000.0);
    banks
        .insert(bank, "clip", AudioBankAsset::Clip(AssetId::new(), Arc::new(clip)))
        .unwrap();
    let id = AssetId::new();
    let document = AudioLanguageVariantsDefinition {
        reference: banks.asset_reference(bank, "clip").unwrap(),
        variants: vec![AudioLanguageVariant {
            language: "fr".into(),
            reference: AssetId::new().to_string(),
        }],
    };
    banks
        .insert(
            bank,
            "line",
            AudioBankAsset::LanguageVariants(id, Arc::new(document.into())),
        )
        .unwrap();
    let status = enter_world(&mut world, |_| set(b"fr")).expect("no world is bound");
    assert_ne!(status, StatusCode::Ok);
    assert_eq!(
        AudioState::of(&world.resource::<Audio>()).language().as_deref(),
        Some("de")
    );
    assert_eq!(banks.info(bank).unwrap().residency_leases, 0);
}

#[test]
fn the_selected_language_reads_back_and_is_empty_before_a_selection() {
    let read = |out: &mut [u8]| {
        // SAFETY: `out` is writable for its whole length.
        unsafe { acacia_audio_delivery_get_language(out.as_mut_ptr(), out.len() as i32) }
    };
    let (sender, _receiver) = crossbeam_channel::bounded(4);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(
        AudioState::new(sender, &acacia_audio_mixer::config::AudioMixerSettings::default()).into_audio(),
    );
    enter_world(&mut world, |_| {
        assert_eq!(read(&mut []), 0);
        assert_eq!(set(b"de-AT"), StatusCode::Ok);
        let mut language = [0; 5];
        assert_eq!(read(&mut language), 5);
        assert_eq!(&language, b"de-AT");
    })
    .expect("no world is bound");
    assert_eq!(read(&mut []), -1);
}
