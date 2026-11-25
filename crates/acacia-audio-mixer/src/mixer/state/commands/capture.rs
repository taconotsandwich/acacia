use super::*;

impl MixerEngine {
    pub(super) fn command_reclaims(&self, command: &AudioCommand) -> usize {
        match command {
            AudioCommand::ReplaceStream { .. } => 3,
            AudioCommand::StopVoice { voice_id, .. } => self.transition_reclaims(*voice_id),
            AudioCommand::StopVoiceAt { voice_id, .. } => self.transition_reclaims(*voice_id) + 1,
            AudioCommand::TransitionGroup(group) => {
                2 + group
                    .old
                    .len()
                    .min(acacia_audio_voice::voice::group::MAX_GROUP_VOICES + 1)
            }
            AudioCommand::PlayGroup(group) => {
                1 + 2 * group
                    .commands
                    .len()
                    .min(acacia_audio_voice::voice::group::MAX_GROUP_VOICES)
            }
            AudioCommand::Captured(captured) => captured
                .command
                .as_ref()
                .map_or(1, |inner| 2 + self.command_reclaims(inner)),
            _ => 2,
        }
    }

    #[allow(clippy::result_large_err)]
    pub(super) fn apply_captured_command(
        &mut self,
        mut captured: Box<acacia_audio_capture_api::CapturedCommand<AudioCommand, MixerEngine>>,
    ) -> Result<(), AudioCommand> {
        if captured.command.is_none() {
            if !self.reclaimer.prepare_objects(2) {
                return Err(AudioCommand::Captured(captured));
            }
            captured
                .checkpoint
                .as_ref()
                .expect("capture boundary owns checkpoint")
                .capture(self);
            if let Some(previous) = self.command_position.attach(&captured.timeline) {
                self.reclaimer.defer(Reclaim::CommandTimeline(previous));
            }
            captured.receipt.applied(
                self.command_position.current(self.clock.current_samples()),
                false,
            );
            self.reclaimer
                .defer(Reclaim::Command(AudioCommand::Captured(captured)));
            return Ok(());
        }
        let inner = captured
            .command
            .as_ref()
            .expect("captured command owns payload");
        let rejected = self.command_exceeds_render_limits(inner);
        if !self
            .reclaimer
            .prepare_objects(2 + self.command_reclaims(inner))
        {
            return Err(AudioCommand::Captured(captured));
        }
        let inner = captured
            .command
            .take()
            .expect("captured command owns payload");
        match self.apply_command(inner) {
            Ok(()) => {
                if let Some(previous) = self.command_position.attach(&captured.timeline) {
                    self.reclaimer.defer(Reclaim::CommandTimeline(previous));
                }
                captured.receipt.applied(
                    self.command_position.command(self.clock.current_samples()),
                    rejected,
                );
                self.reclaimer
                    .defer(Reclaim::Command(AudioCommand::Captured(captured)));
                Ok(())
            }
            Err(inner) => {
                captured.command = Some(inner);
                Err(AudioCommand::Captured(captured))
            }
        }
    }
}
