use super::*;
use crate::{AudioClip, AudioClipData, AudioError, VoiceStart};

/// A graph playback node shares the voice renderer's resampler, history and
/// loop boundary handling. Its storage is prepared before entering the mixer.
#[derive(Debug)]
pub(crate) struct GraphClip {
    voice: ActiveVoice,
    scratch: RenderScratch,
    sample_rate: u32,
    playing: bool,
}

impl GraphClip {
    pub(crate) fn new(
        clip: &AudioClip,
        sample_rate: u32,
        looping: bool,
        autoplay: bool,
    ) -> Result<Self, AudioError> {
        crate::state::validate_clip(clip, sample_rate)?;
        let AudioClipData::Buffer(data) = &clip.data else {
            return Err(AudioError::InvalidParameter {
                name: "graph clip",
                reason: "requires buffered PCM",
            });
        };
        crate::resample::prepare_resampling();
        let mut scratch = RenderScratch::default();
        scratch.prepare(RenderLimits::new(1, usize::from(clip.channels)));
        let voice = ActiveVoice::new(
            VoiceId(0),
            VoiceSampleSource::Buffer(Arc::clone(data)),
            clip.sample_rate,
            clip.channels,
            VoiceStart {
                looping,
                ..VoiceStart::default()
            },
            sample_rate,
            4.0,
        );
        Ok(Self {
            voice,
            scratch,
            sample_rate,
            playing: autoplay,
        })
    }

    pub(crate) fn restart(&mut self) {
        self.voice.seek_to(0);
        self.playing = true;
    }

    pub(crate) fn stop(&mut self) {
        self.playing = false;
    }

    pub(crate) fn sample(&mut self, dsp_sample: u64, rate: f32) -> ([f32; 2], bool) {
        if !self.playing || rate <= 0.0 || !rate.is_finite() {
            return ([0.0; 2], false);
        }
        if matches!(&self.voice.sample_source, VoiceSampleSource::Buffer(data) if data.is_empty()) {
            self.playing = false;
            return ([0.0; 2], true);
        }
        let channels = usize::from(self.voice.clip_channels);
        let rate = f64::from(self.voice.clip_sample_rate) * f64::from(rate.min(4.0));
        let result = source::render_source(
            &mut self.voice,
            RenderCallbackShape {
                frames: 1,
                channels,
                sample_rate: self.sample_rate,
                sample_count: channels,
                max_pitch: 4.0,
                dsp_sample,
                compensation_tail: 0,
            },
            &ListenerState::default(),
            343.0,
            &mut self.scratch,
            Some(&[rate]),
        );
        let finished = match result {
            source::SourceRenderResult::Finished => true,
            source::SourceRenderResult::Rendered { finished, .. } => finished,
            source::SourceRenderResult::Skipped => false,
        };
        self.playing &= !finished;
        let mut output = [0.0; 2];
        for (value, sample) in output.iter_mut().zip(&self.scratch.channel_matched) {
            *value = *sample;
        }
        (output, finished)
    }
}
