use super::*;
use crate::decode::{VideoDecoder, VideoFrame};

struct FailsAfterPicture {
    first: Option<VideoFrame>,
}

impl VideoDecoder for FailsAfterPicture {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        self.first
            .take()
            .map(Some)
            .ok_or_else(|| VideoError::Decode("late decode failure".into()))
    }
    fn seek(&mut self, _time: f64) -> Result<(), VideoError> {
        Ok(())
    }
    fn dimensions(&self) -> (u32, u32) {
        (1, 1)
    }
    fn frame_rate(&self) -> f32 {
        25.0
    }
    fn duration(&self) -> f64 {
        1.0
    }
    fn frame_count(&self) -> Option<usize> {
        None
    }
    fn audio_metadata(&self) -> Option<crate::VideoAudioMetadata> {
        None
    }
    fn codec(&self) -> crate::VideoCodec {
        crate::VideoCodec::Av1
    }
    fn container(&self) -> crate::VideoContainer {
        crate::VideoContainer::WebM
    }
}

#[test]
fn workload_rejects_a_decoder_failure_after_successful_playback() {
    let budget = Arc::new(crate::decode::budget::DecodeBudget::for_host());
    let clip = VideoClip::from_bytes_internal(STEREO).unwrap();
    let (mut decoder, _) = clip.open_decoder(budget.threads_per_decoder()).unwrap();
    let first = decoder.next_frame().unwrap().unwrap();
    drop(decoder);
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, clip));
    let clip = handle.get().unwrap();
    let mut session = PlaybackSession::new(handle, "late-failure".into(), Arc::clone(&budget));
    session.stream = Some(crate::stream::tests::stream_over_decoder(
        clip,
        &budget,
        Box::new(FailsAfterPicture { first: Some(first) }),
    ));
    session.set_clock_source(ClockSource::Manual);
    session.play();
    let deadline = Instant::now() + Duration::from_secs(5);
    while session.presented().is_none() {
        let update = session.tick(0.0, None);
        assert_playback_healthy(&session, &update);
        assert!(Instant::now() < deadline, "first picture did not arrive");
        std::thread::yield_now();
    }
    session.seek(0.02);
    let failed = loop {
        let update = session.tick(0.0, None);
        if update.readiness == VideoReadiness::Failed {
            break update;
        }
        assert_playback_healthy(&session, &update);
        assert!(Instant::now() < deadline, "late decoder failure did not arrive");
        std::thread::yield_now();
    };
    assert_eq!(
        session.readiness(),
        VideoReadiness::Ready,
        "asset itself is still loaded"
    );
    assert!(
        failed
            .events
            .iter()
            .any(|event| matches!(event, VideoEventKind::Error(_)))
    );
    assert!(
        session
            .last_error()
            .unwrap()
            .to_string()
            .contains("late decode failure")
    );
    let rejects = |update: &SessionUpdate| {
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert_playback_healthy(&session, update);
            }))
            .is_err(),
            "workload accepted a failed playback operation"
        );
    };
    rejects(&failed);
    rejects(&SessionUpdate {
        readiness: VideoReadiness::Ready,
        events: failed.events,
        reloaded: false,
    });
    rejects(&SessionUpdate {
        readiness: VideoReadiness::Ready,
        events: Vec::new(),
        reloaded: false,
    });
}
