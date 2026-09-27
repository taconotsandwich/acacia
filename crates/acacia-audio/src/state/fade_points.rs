use super::AudioState;
use crate::{AudioCommand, AudioError, FadeCurve, FadePoint, VoiceId};
use std::ops::RangeInclusive;

impl AudioState {
    pub fn fade_points(&self, voice: VoiceId) -> Result<&[FadePoint], AudioError> {
        Ok(self.tracked(voice)?.fade_points.points())
    }

    pub fn set_fade_points(
        &mut self,
        voice: VoiceId,
        points: &[FadePoint],
    ) -> Result<(), AudioError> {
        self.tracked(voice)?;
        self.install_fade_curve(voice, FadeCurve::new(points)?)
    }

    pub fn add_fade_point(&mut self, voice: VoiceId, point: FadePoint) -> Result<(), AudioError> {
        let curve = self.tracked(voice)?.fade_points.with_point(point)?;
        self.install_fade_curve(voice, curve)
    }

    pub fn remove_fade_points(
        &mut self,
        voice: VoiceId,
        range: RangeInclusive<u64>,
    ) -> Result<(), AudioError> {
        let curve = self.tracked(voice)?.fade_points.without_points(range)?;
        self.install_fade_curve(voice, curve)
    }

    fn install_fade_curve(
        &mut self,
        voice_id: VoiceId,
        curve: FadeCurve,
    ) -> Result<(), AudioError> {
        self.send_control(AudioCommand::SetVoiceFadePoints {
            voice_id,
            curve: curve.clone(),
        })?;
        self.tracked_voices
            .get_mut(&voice_id)
            .expect("validated voice")
            .fade_points = curve;
        Ok(())
    }
}
