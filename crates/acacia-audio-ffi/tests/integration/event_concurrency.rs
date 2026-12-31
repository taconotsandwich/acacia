use super::*;
use acacia_audio_ffi::ffi_types::{FfiAudioConcurrencyGroup, FfiAudioConcurrencyOptions};

#[test]
fn concurrency_notice_polling_works_with_and_without_events_and_embeds_inline_payloads() {
    use acacia_audio_ffi::ffi_types::FfiAudioConcurrencyDiagnostics;
    use acacia_events::{
        ArenaReader, DRAIN_FLAG_ADVANCE_CURSOR, EngineEventQueue, EventBlock, EventId, FfiEngineEvent,
        FfiEngineEventBatchInfo,
    };
    use acacia_scripting_core::ffi::events::acacia_events_drain;

    fn play(clip: u64, concurrency: &FfiAudioConcurrencyOptions, out: Out<'_, u32>) -> StatusCode {
        // SAFETY: the spatializer name, the markers and the curve are null with
        // zero lengths, and the concurrency options name one group of readable bytes.
        unsafe {
            acacia_audio_play(
                clip,
                None,
                std::ptr::null(),
                0,
                None,
                std::ptr::null(),
                0,
                Some(concurrency),
                None,
                None,
                std::ptr::null(),
                0,
                out,
            )
        }
    }

    fn drain_one() -> Vec<(FfiEngineEvent, Vec<u8>)> {
        let mut out = [FfiEngineEvent::default(); 8];
        let mut arena = [0u8; 512];
        let mut info = FfiEngineEventBatchInfo::default();
        // SAFETY: buffers are valid for their lengths.
        let status = unsafe {
            acacia_events_drain(
                EventBlock::AUDIO_MASK,
                0,
                0,
                DRAIN_FLAG_ADVANCE_CURSOR,
                out.as_mut_ptr(),
                out.len() as i32,
                arena.as_mut_ptr(),
                arena.len() as i32,
                Out::from(&mut info),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        out[..info.read_count as usize]
            .iter()
            .map(|e| {
                let s = e.payload_offset as usize;
                let end = s + e.payload_len as usize;
                (*e, arena[s..end].to_vec())
            })
            .collect()
    }

    for with_events in [false, true] {
        let (mut world, _receiver) = audio_world();
        world.insert_resource(EngineEventQueue::new());
        AudioState::of_mut(&mut world.resource_mut::<Audio>())
            .configure_concurrency("對話", AudioConcurrencySettings::default())
            .unwrap();
        assert!(world.get_resource::<AudioEvents>().is_none());
        if with_events {
            let events = AudioEvents::new(AudioState::of(&world.resource::<Audio>()), 16, 123).unwrap();
            world.insert_resource(events);
        }
        let name = "對話".as_bytes();
        let group = FfiAudioConcurrencyGroup {
            name: name.as_ptr(),
            length: name.len() as u32,
        };
        let concurrency = FfiAudioConcurrencyOptions {
            groups: &group,
            group_count: 1,
            owner: u64::MAX,
            protect_from_stealing: 0,
        };
        enter_world(&mut world, |scope| {
            let clip = make_audio_handle();
            let voice = written(|out| play(clip, &concurrency, out)).unwrap();
            assert_eq!(
                kept(1234, |out| play(clip, &concurrency, out)),
                (StatusCode::InvalidArgument, 1234)
            );
            scope.with_mut(|world| {
                let mut state = AudioState::from_audio(world.remove_resource::<Audio>().unwrap());
                let mut queue = world.resource_mut::<EngineEventQueue>();
                assert_eq!(state.flush_concurrency_to_engine_queue(&mut queue), 1);
                world.insert_resource(state.into_audio());
            });
            let batch = drain_one();
            assert_eq!(batch.len(), 1);
            let (evt, payload) = &batch[0];
            assert_eq!(evt.event_id, EventId::AUDIO_CONCURRENCY_DECISION.0);
            assert_eq!(evt.source_id, u64::MAX);
            assert_eq!(evt.u32_0, 48_000);
            let mut r = ArenaReader::new(payload);
            assert_eq!(r.read_u8(), Some(AudioConcurrencyDecisionKind::Rejected as u8));
            assert_eq!(r.read_u8(), Some(1)); // Voice
            assert_eq!(r.read_u8(), Some(255)); // None
            assert_eq!(r.read_u8(), Some(AudioConcurrencyScope::Group as u8));
            assert_eq!(r.read_u8(), Some(AudioConcurrencyReason::CountLimit as u8));
            assert_eq!(r.read_u8(), Some(0)); // PreventNew
            assert_eq!(r.read_str(), Some("對話"));

            let other = FfiAudioConcurrencyOptions {
                owner: 7,
                ..concurrency
            };
            assert_eq!(kept(1234, |out| play(clip, &other, out)).0, StatusCode::InvalidArgument);
            scope.with_mut(|world| {
                let mut state = AudioState::from_audio(world.remove_resource::<Audio>().unwrap());
                let mut queue = world.resource_mut::<EngineEventQueue>();
                assert_eq!(state.flush_concurrency_to_engine_queue(&mut queue), 1);
                world.insert_resource(state.into_audio());
            });
            let batch = drain_one();
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0].0.source_id, 7);
            assert!(drain_one().is_empty());

            let mut diagnostics = FfiAudioConcurrencyDiagnostics {
                rejected: 0,
                stolen: 0,
                dropped_notices: 0,
            };
            assert_eq!(
                acacia_audio_concurrency_get_diagnostics(Out::from(&mut diagnostics)),
                StatusCode::Ok
            );
            assert_eq!(
                (diagnostics.rejected, diagnostics.stolen, diagnostics.dropped_notices),
                (2, 0, 0)
            );
            assert_eq!(acacia_audio_voice_stop(voice, 0, 0), StatusCode::Ok);
            release_asset_handle(clip).unwrap();
        })
        .expect("no world is bound");
    }
}
