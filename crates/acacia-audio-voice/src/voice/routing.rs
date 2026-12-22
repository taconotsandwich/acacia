use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::{AudioBusId, AudioError};

pub const MAX_VOICE_SENDS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VoiceSend {
    pub bus: AudioBusId,
    pub level: f32,
    #[serde(default)]
    pub tap: AudioSendTap,
}

pub fn update_send(sends: &mut [Option<VoiceSend>; MAX_VOICE_SENDS], send: VoiceSend) -> Result<(), AudioError> {
    if !send.level.is_finite() || send.level < 0.0 {
        return Err(AudioError::InvalidParameter {
            name: "send level",
            reason: "must be finite and non-negative",
        });
    }
    let existing = send_slot(sends, send.bus, send.tap);
    if send.level == 0.0 {
        if let Some(slot) = existing {
            sends[slot] = None;
        }
        return Ok(());
    }
    let slot = existing
        .or_else(|| sends.iter().position(Option::is_none))
        .ok_or(AudioError::InvalidParameter {
            name: "send",
            reason: "voice has no free send slots",
        })?;
    sends[slot] = Some(send);
    Ok(())
}

pub fn send_slot(sends: &[Option<VoiceSend>], bus: AudioBusId, tap: AudioSendTap) -> Option<usize> {
    sends
        .iter()
        .position(|send| send.is_some_and(|send| send.bus == bus && send.tap == tap))
}

pub fn remap_send_values<T: Default>(
    previous: &[Option<VoiceSend>],
    next: &[Option<VoiceSend>; MAX_VOICE_SENDS],
    values: &mut [T],
) -> [T; MAX_VOICE_SENDS] {
    std::array::from_fn(|slot| {
        next[slot]
            .and_then(|send| send_slot(previous, send.bus, send.tap))
            .map(|previous| std::mem::take(&mut values[previous]))
            .unwrap_or_default()
    })
}
