use super::{EventInstance, EventLayer};
use crate::{AudioClip, BusId, Fade, PlayOptions};

pub(super) struct EventVoiceOptions {
    pub bus: BusId,
    pub volume: f32,
    pub playback_rate: f32,
    pub time_stretch: crate::TimeStretchOptions,
    pub seconds: f64,
    pub at: crate::ScheduledTime,
    pub fade: Fade,
}

impl EventVoiceOptions {
    pub fn build(
        &self,
        instance: &EventInstance,
        clip: &AudioClip,
        layer: Option<&EventLayer>,
        offset: glam::Vec3,
        markers: bool,
    ) -> PlayOptions {
        let playback_rate = (self.playback_rate * layer.map_or(1.0, |layer| layer.playback_rate))
            .clamp(1.0 / 16.0, 4.0);
        let time_stretch = self.time_stretch;
        PlayOptions {
            listeners: instance.effective_listeners(),
            concurrency: Default::default(),
            time_stretch,
            preset: Some(crate::VoicePreset {
                effects: instance.effects.clone(),
                sends: instance.sends.iter().flatten().copied().collect(),
                modulators: instance
                    .modulators
                    .map(|value| value.map(|value| value.definition))
                    .to_vec(),
            }),
            use_clip_markers: false,
            spatializer: instance.definition.spatializer.clone(),
            bus: self.bus,
            volume: (f64::from(self.volume) * f64::from(layer.map_or(1.0, |layer| layer.volume)))
                .min(f64::from(f32::MAX)) as f32,
            playback_rate,
            start_seconds: (self.seconds
                * if layer.is_some() {
                    f64::from(playback_rate) * f64::from(time_stretch.tempo)
                } else {
                    1.0
                })
            .min(clip.frames as f64 / f64::from(clip.sample_rate))
                as f32,
            priority: instance.definition.priority,
            fade_in: self.fade,
            loop_region: instance
                .definition
                .timeline
                .loop_region
                .as_ref()
                .filter(|_| !instance.key_off)
                .map(|region| {
                    (f64::from(region.start) * f64::from(clip.sample_rate)).round() as u64
                        ..(f64::from(region.end) * f64::from(clip.sample_rate)).round() as u64
                }),
            marker_positions: if markers {
                instance
                    .definition
                    .timeline
                    .markers
                    .iter()
                    .map(|marker| marker.position_seconds)
                    .chain(
                        instance
                            .definition
                            .timeline
                            .actions
                            .iter()
                            .map(|action| action.position_seconds),
                    )
                    .collect()
            } else {
                Vec::new()
            },
            placement: super::update::offset_placement(
                instance.inherited.placement.or(instance.placement),
                instance.position,
                offset,
            ),
            start_at: Some(self.at.clone()),
            ..Default::default()
        }
    }
}
