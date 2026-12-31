use super::speakers::SpeakerPanner;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{
    AudioChannelMixMatrix, AudioError, AudioMemory, AudioMemoryCategory, AudioSpeaker, AudioSpeakerLayout,
};

#[derive(Debug)]
pub struct SpeakerOutput {
    pub channels: usize,
    pub panner: SpeakerPanner,
    pub lfe: Option<usize>,
    sides: [i8; 18],
    to_stereo: [[f32; 18]; 2],
    from_stereo: [[f32; 2]; 18],
}

impl SpeakerOutput {
    pub fn new(layout: &AudioSpeakerLayout, memory: &AudioMemory) -> Result<Option<Self>, AudioError> {
        let Some(speakers) = layout.speakers() else {
            return Ok(None);
        };
        // Both matrices overlap; each temporary stereo layout is released
        // before the next is built. Layouts have at most eighteen speakers.
        let bytes = 4 * layout.channels() * size_of::<f32>() + 2 * size_of::<AudioSpeaker>();
        let _temporary = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        let to_stereo = AudioChannelMixMatrix::for_layouts(layout, &AudioSpeakerLayout::stereo());
        let panner = SpeakerPanner::new(layout, memory)?;
        let from_stereo = stereo_output(layout, &panner);
        Ok(Some(Self {
            channels: layout.channels(),
            panner,
            lfe: speakers
                .iter()
                .position(|speaker| *speaker == AudioSpeaker::LowFrequency),
            sides: std::array::from_fn(|index| match speakers.get(index) {
                Some(
                    AudioSpeaker::FrontLeft
                    | AudioSpeaker::BackLeft
                    | AudioSpeaker::SideLeft
                    | AudioSpeaker::FrontLeftOfCenter
                    | AudioSpeaker::TopFrontLeft
                    | AudioSpeaker::TopBackLeft,
                ) => -1,
                Some(
                    AudioSpeaker::FrontRight
                    | AudioSpeaker::BackRight
                    | AudioSpeaker::SideRight
                    | AudioSpeaker::FrontRightOfCenter
                    | AudioSpeaker::TopFrontRight
                    | AudioSpeaker::TopBackRight,
                ) => 1,
                _ => 0,
            }),
            to_stereo: std::array::from_fn(|ear| {
                std::array::from_fn(|channel| to_stereo.get_gain(ear, channel).unwrap_or(0.0))
            }),
            from_stereo,
        }))
    }

    pub fn stereo(&self, input: &[f32]) -> [f32; 2] {
        std::array::from_fn(|ear| {
            input
                .iter()
                .zip(self.to_stereo[ear])
                .map(|(sample, gain)| sample * gain)
                .sum()
        })
    }

    pub fn mono(&self, input: &[f32]) -> f32 {
        let stereo = self.stereo(input);
        (stereo[0] + stereo[1]) * 0.5
    }

    // Recover the level of a mono source after its default upmix. Explicit
    // matrix gains remain authoritative, and multichannel sources fold down.
    pub fn mono_normalizer(&self, default: Option<&AudioChannelMixMatrix>, channels: usize) -> f32 {
        let mut routed = [0.0; 18];
        for (index, gain) in routed.iter_mut().enumerate().take(channels) {
            *gain = default.map_or(1.0, |matrix| matrix.get_gain(index, 0).unwrap_or(0.0));
        }
        let gain = self.mono(&routed[..channels]);
        if gain.abs() > 1e-6 { 1.0 / gain } else { 0.0 }
    }

    pub fn pan_gain(&self, channel: usize, pan: f32) -> f32 {
        match self.sides[channel] {
            -1 => 1.0 - pan.max(0.0),
            1 => 1.0 + pan.min(0.0),
            _ => 1.0,
        }
    }

    pub fn add_stereo(&self, output: &mut [f32], stereo: [f32; 2], gain: f32) {
        for (sample, weights) in output.iter_mut().zip(self.from_stereo) {
            *sample += (stereo[0] * weights[0] + stereo[1] * weights[1]) * gain;
        }
    }
}

fn stereo_output(layout: &AudioSpeakerLayout, panner: &SpeakerPanner) -> [[f32; 2]; 18] {
    let matrix = AudioChannelMixMatrix::for_layouts(&AudioSpeakerLayout::stereo(), layout);
    let mut output: [[f32; 2]; 18] =
        std::array::from_fn(|channel| std::array::from_fn(|ear| matrix.get_gain(channel, ear).unwrap_or(0.0)));
    let mut full_range = layout
        .speakers()
        .unwrap()
        .iter()
        .enumerate()
        .filter(|(_, speaker)| **speaker != AudioSpeaker::LowFrequency)
        .map(|(index, _)| index);
    if let (Some(channel), None) = (full_range.next(), full_range.next()) {
        output[channel] = [0.5; 2];
        return output;
    }
    for (ear, azimuth) in [-30.0_f32, 30.0].into_iter().enumerate() {
        if output.iter().all(|row| row[ear] == 0.0) {
            let angle = azimuth.to_radians();
            let gains = panner.gains(glam::Vec3::new(angle.sin(), 0.0, angle.cos()));
            for (row, gain) in output.iter_mut().zip(gains) {
                row[ear] = gain;
            }
        }
    }
    if output.iter().all(|row| (row[0] - row[1]).abs() < 1e-6) {
        for row in &mut output {
            row[0] *= 0.5;
            row[1] *= 0.5;
        }
    }
    output
}
