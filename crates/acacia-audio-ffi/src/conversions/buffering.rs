use super::IntoFfi;
use acacia_scripting_core::FfiAudioStreamBuffering;

impl IntoFfi<FfiAudioStreamBuffering> for acacia_audio_mixer::AudioStreamBuffering {
    fn into_ffi(self) -> FfiAudioStreamBuffering {
        let value = self;
        let mut present = 0;
        let mut result = FfiAudioStreamBuffering {
            requested_frames: field(value.requested_frames, 1, &mut present),
            requested_latency_nanos: field(value.requested_latency_nanos, 2, &mut present),
            callback_frames: field(value.callback_frames, 4, &mut present),
            maximum_frames: field(value.maximum_frames, 8, &mut present),
            target_frames: field(value.target_frames, 16, &mut present),
            prebuffer_frames: field(value.prebuffer_frames, 32, &mut present),
            minimum_request_frames: field(value.minimum_request_frames, 64, &mut present),
            fragment_frames: field(value.fragment_frames, 128, &mut present),
            device_latency_nanos: field(value.device_latency_nanos, 256, &mut present),
            present: 0,
        };
        result.present = present;
        result
    }
}
fn field<T: Default>(value: Option<T>, bit: u32, present: &mut u32) -> T {
    if let Some(value) = value {
        *present |= bit;
        value
    } else {
        T::default()
    }
}
