use super::EventTick;
use crate::AudioError;
use crate::event::{AudioEventId, AudioEvents, EventInstance, MusicPlaylist, gate};

impl AudioEvents {
    pub(super) fn update_playlist(
        &mut self,
        _id: AudioEventId,
        _instance: &mut EventInstance,
        _tick: &mut EventTick<'_>,
        _playlist: &MusicPlaylist,
    ) -> Result<(), AudioError> {
        Err(gate::music::playlist())
    }
}
