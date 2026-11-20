use std::panic::{RefUnwindSafe, UnwindSafe};

#[test]
fn public_clock_types_keep_their_unwind_safety_bounds() {
    fn compatible<T: UnwindSafe + RefUnwindSafe>() {}
    compatible::<crate::DspClock>();
    compatible::<crate::AudioClock>();
    compatible::<crate::PlayOptions>();
    compatible::<acacia_audio_mixer::voice::stream::StreamingVoiceConsumer>();
    fn unwind<T: UnwindSafe>() {}
    unwind::<crate::AudioPcmSubscription>();
}
