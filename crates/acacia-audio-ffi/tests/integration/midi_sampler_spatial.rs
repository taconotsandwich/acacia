use super::*;
use acacia_audio::VoiceId;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::ffi::entity::acacia_entity_create;

fn play_at(bank: u64, dimension: u8, x: f32, out: Out<'_, u32>) -> StatusCode {
    // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
    unsafe {
        acacia_audio_play_midi_at(
            bank,
            0,
            Some(&defaults()),
            None,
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
            dimension,
            x,
            2.0,
            3.0,
            out,
        )
    }
}

fn play_attached(bank: u64, entity: FfiEntity, out: Out<'_, u32>) -> StatusCode {
    // SAFETY: the spatializer name, the markers and the curve are null with zero lengths.
    unsafe {
        acacia_audio_play_midi_attached(
            bank,
            0,
            Some(&defaults()),
            None,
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
            entity,
            3,
            out,
        )
    }
}

#[test]
fn midi_sampler_spatial_creation_and_attachment_reject_invalid_placement() {
    let (mut world, rx) = super::super::support::source_world();
    let voice = enter_world(&mut world, |scope| {
        let bank = bank();
        let mut voice = 99;
        for dimension in [2, 3] {
            assert_eq!(
                play_at(bank.0, dimension, 1.0, Out::from(&mut voice)),
                StatusCode::Ok
            );
            assert!(matches!(rx.recv().unwrap(), AudioCommand::PlayMidi { .. }));
        }
        for (dimension, x) in [(1, 0.0), (2, f32::NAN), (3, f32::INFINITY)] {
            assert_eq!(
                kept(voice, |out| play_at(bank.0, dimension, x, out)),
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
                acacia_ecs::GlobalTransform3D::default(),
            );
        });
        assert_eq!(
            play_attached(bank.0, entity, Out::from(&mut voice)),
            StatusCode::Ok
        );
        voice
    })
    .expect("no world is bound");
    assert_eq!(
        world
            .resource::<AudioState>()
            .tracked_audio_sources
            .values()
            .next()
            .unwrap(),
        &[VoiceId(voice)]
    );
}
