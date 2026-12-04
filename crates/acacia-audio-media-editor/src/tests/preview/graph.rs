//! The audition engine with no device keeps the pace of the time that passes.

use std::time::Instant;

use acacia_audio::AudioState;
use acacia_audio_session_editor::output::PreviewOutput;

use super::AuditionEngine;

fn rendered_frames(engine: &AuditionEngine) -> u64 {
    engine
        .app
        .world
        .resource::<AudioState>()
        .clock_handle()
        .current_samples()
}

#[test]
fn an_engine_with_no_device_renders_the_time_that_passed_and_no_more() {
    let began = Instant::now();
    let mut engine = AuditionEngine::start(PreviewOutput::Manual).unwrap();
    let rate = f64::from(engine.app.world.resource::<AudioState>().clock_handle().sample_rate());
    let start = rendered_frames(&engine);

    acacia_benchmark_support::wait_until("the engine never rendered", None, || {
        engine.pump();
        (rendered_frames(&engine) > start).then_some(())
    });
    for _ in 0..3 {
        engine.pump();
    }

    let rendered = (rendered_frames(&engine) - start) as f64;
    let passed = began.elapsed().as_secs_f64() * rate;
    assert!(
        rendered <= passed,
        "rendered {rendered} frames in {passed} frames of time"
    );
}
