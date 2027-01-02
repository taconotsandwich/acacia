use super::*;
use acacia_audio::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_ffi::device::placement::{PLACEMENT_AT_2D, PLACEMENT_AT_3D, PLACEMENT_ATTACHED_3D};
use acacia_audio_ffi::ffi_types::FfiAudioPlacement;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::ffi::entity::acacia_entity_create;

const PLAY_OPT_PLACEMENT: u32 = 1 << 18;

fn play_with_placement(bank: u64, placement: FfiAudioPlacement, out: Out<'_, u32>) -> StatusCode {
    let options = FfiAudioPlayOptions {
        flags: PLAY_OPT_PLACEMENT,
        placement,
        ..Default::default()
    };
    // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
    unsafe {
        acacia_audio_play_midi(
            bank,
            0,
            Some(&defaults()),
            Some(&options),
            null(),
            0,
            None,
            null(),
            0,
            None,
            None,
            None,
            null(),
            0,
            out,
        )
    }
}

fn play_at(bank: u64, kind: u8, x: f32, out: Out<'_, u32>) -> StatusCode {
    play_with_placement(
        bank,
        FfiAudioPlacement {
            x,
            y: 2.0,
            z: 3.0,
            kind,
            ..Default::default()
        },
        out,
    )
}

fn play_attached(bank: u64, entity: FfiEntity, out: Out<'_, u32>) -> StatusCode {
    play_with_placement(
        bank,
        FfiAudioPlacement {
            entity,
            kind: PLACEMENT_ATTACHED_3D,
            ..Default::default()
        },
        out,
    )
}

#[test]
fn midi_sampler_spatial_creation_and_attachment_reject_invalid_placement() {
    let (mut world, rx) = super::super::support::source_world();
    let voice = enter_world(&mut world, |scope| {
        let bank = bank();
        let mut voice = 99;
        for kind in [PLACEMENT_AT_2D, PLACEMENT_AT_3D] {
            assert_eq!(play_at(bank.0, kind, 1.0, Out::from(&mut voice)), StatusCode::Ok);
            assert!(matches!(rx.recv().unwrap(), AudioCommand::PlayMidi { .. }));
        }
        for (kind, x) in [(0, 0.0), (PLACEMENT_AT_2D, f32::NAN), (PLACEMENT_AT_3D, f32::INFINITY)] {
            assert_eq!(
                kept(voice, |out| play_at(bank.0, kind, x, out)),
                (StatusCode::InvalidArgument, voice)
            );
            assert!(rx.is_empty());
        }
        let entity = acacia_entity_create();
        assert_eq!(
            kept(voice, |out| play_attached(bank.0, entity, out)),
            (StatusCode::InvalidArgument, voice)
        );
        scope.with_mut(|world| {
            world.add_component(
                acacia_core::Entity::from(entity),
                acacia_ecs::WorldTransform3D::default(),
            );
        });
        assert_eq!(play_attached(bank.0, entity, Out::from(&mut voice)), StatusCode::Ok);
        voice
    })
    .expect("no world is bound");
    assert_eq!(
        AudioState::of(&world.resource::<Audio>())
            .tracked_audio_sources
            .values()
            .next()
            .unwrap(),
        &[AudioVoiceId::from_raw(voice)]
    );
}
