use serde::{Deserialize, Serialize};

use crate::{AudioEvents, AudioMixer, AudioState, BeatClock};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerInspection {}

pub(super) fn capture(
    _audio: &AudioState,
    _mixer: &AudioMixer,
    _events: Option<&AudioEvents>,
    _beat: Option<&BeatClock>,
) -> Option<ContainerInspection> {
    None
}
