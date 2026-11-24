use super::RecordedAnalyzerDefinition;
use crate::command_capture::replay::invalid;
use acacia_audio_capture_api::RecordedAnalyzerEvent;
use acacia_audio_core::AudioError;

pub(super) fn validate_event(
    event: RecordedAnalyzerEvent,
    definition: &RecordedAnalyzerDefinition,
) -> Result<(), AudioError> {
    let valid = match event {
        RecordedAnalyzerEvent::FileWrite(write) => {
            definition.allows_file_capture()
                && write.frames <= 8192
                && write.accepted <= write.frames
                && (!(write.paused || write.stopped || write.finished) || write.accepted == 0)
        }
        RecordedAnalyzerEvent::ClipWrite(write) => {
            matches!(definition, RecordedAnalyzerDefinition::Recording { .. })
                && write.frames <= 8192
                && write.accepted <= write.frames
                && (!write.paused || (write.accepted == 0 && !write.limit_reached))
        }
        RecordedAnalyzerEvent::PcmState { .. } => matches!(
            definition,
            RecordedAnalyzerDefinition::Pcm { .. } | RecordedAnalyzerDefinition::Recording { .. }
        ),
        RecordedAnalyzerEvent::PcmWrite { frames, accepted } => {
            matches!(definition, RecordedAnalyzerDefinition::Pcm { .. })
                && frames > 0
                && frames <= 8192
                && accepted <= frames
        }
        RecordedAnalyzerEvent::Block(block) => {
            block.channels != 0
                && block.channels <= acacia_audio_core::MAX_AUDIO_CHANNELS
                && block.sample_rate != 0
                && block.sample_rate <= 384000
                && block.samples <= 8192 * block.channels
                && block.samples.is_multiple_of(block.channels)
                && (!block.reset || definition.allows_reset())
        }
        RecordedAnalyzerEvent::Onset {
            strength_bits,
            sample_rate,
            ..
        } => {
            definition.allows_onsets()
                && sample_rate != 0
                && sample_rate <= 384000
                && f32::from_bits(strength_bits).is_finite()
                && f32::from_bits(strength_bits) > 0.0
        }
    };
    if valid {
        Ok(())
    } else {
        Err(invalid("invalid recorded analyzer observation"))
    }
}
