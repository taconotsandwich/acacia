use super::{MAX_AUDIO_CHANNELS, Speaker, SpeakerLayout, invalid};
use crate::AudioError;
use serde::{Deserialize, Serialize};

/// Row-major gains: output channel is the row, input channel is the column.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(try_from = "MatrixData")]
pub struct ChannelMixMatrix {
    input_channels: u16,
    output_channels: u16,
    gains: Vec<f32>,
    identity_mismatches: usize,
}

#[derive(Serialize, Deserialize)]
struct MatrixData<G = Vec<f32>> {
    input_channels: u16,
    output_channels: u16,
    gains: G,
}

impl TryFrom<MatrixData> for ChannelMixMatrix {
    type Error = AudioError;
    fn try_from(data: MatrixData) -> Result<Self, Self::Error> {
        Self::new(data.input_channels, data.output_channels, data.gains)
    }
}

impl Serialize for ChannelMixMatrix {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        MatrixData {
            input_channels: self.input_channels,
            output_channels: self.output_channels,
            gains: self.gains.as_slice(),
        }
        .serialize(serializer)
    }
}

impl ChannelMixMatrix {
    pub fn new(
        input_channels: u16,
        output_channels: u16,
        gains: Vec<f32>,
    ) -> Result<Self, AudioError> {
        validate(input_channels, output_channels, &gains)?;
        Ok(Self {
            input_channels,
            output_channels,
            identity_mismatches: identity_mismatches(usize::from(input_channels), &gains),
            gains,
        })
    }

    pub fn input_channels(&self) -> usize {
        usize::from(self.input_channels)
    }
    pub fn output_channels(&self) -> usize {
        usize::from(self.output_channels)
    }

    pub fn gains(&self) -> &[f32] {
        &self.gains
    }

    pub fn gain(&self, output: usize, input: usize) -> Option<f32> {
        (output < self.output_channels() && input < self.input_channels())
            .then(|| self.gains[output * self.input_channels() + input])
    }

    pub fn set_gain(&mut self, output: usize, input: usize, gain: f32) -> Result<(), AudioError> {
        if output >= self.output_channels() || input >= self.input_channels() || !gain.is_finite() {
            return Err(invalid(
                "matrix channel index must be in range and gain must be finite",
            ));
        }
        let index = output * self.input_channels() + input;
        let expected = if input == output { 1.0 } else { 0.0 };
        self.identity_mismatches -= usize::from(self.gains[index] != expected);
        self.identity_mismatches += usize::from(gain != expected);
        self.gains[index] = gain;
        Ok(())
    }

    /// Replace complete interleaved frames without allocation. Output length
    /// must match the converted input length; validation precedes all writes.
    pub fn process(&self, input: &[f32], output: &mut [f32]) -> Result<(), AudioError> {
        process_known(
            self.input_channels(),
            self.output_channels(),
            &self.gains,
            input,
            output,
            self.is_identity(),
        )
    }

    fn is_identity(&self) -> bool {
        self.input_channels == self.output_channels && self.identity_mismatches == 0
    }

    /// Named speakers are matched by position, with missing center/surround
    /// signals folded into remaining speakers. LFE is never synthesized or
    /// folded into full-range speakers. Discrete layouts map channel indices.
    pub fn for_layouts(input: &SpeakerLayout, output: &SpeakerLayout) -> Self {
        let mut matrix = Self {
            input_channels: input.channels() as u16,
            output_channels: output.channels() as u16,
            gains: vec![0.0; input.channels() * output.channels()],
            identity_mismatches: 0,
        };
        match (input.speakers(), output.speakers()) {
            (Some(source), Some(destination)) => {
                for (column, speaker) in source.iter().enumerate() {
                    for (row, gain) in speaker_gains(*speaker, source, destination)
                        .into_iter()
                        .enumerate()
                        .take(destination.len())
                    {
                        matrix.gains[row * source.len() + column] = gain;
                    }
                }
            }
            _ => {
                for index in 0..input.channels().min(output.channels()) {
                    matrix.gains[index * input.channels() + index] = 1.0;
                }
            }
        }
        matrix.identity_mismatches = identity_mismatches(matrix.input_channels(), &matrix.gains);
        matrix
    }
}

pub(crate) fn validate(inputs: u16, outputs: u16, gains: &[f32]) -> Result<(), AudioError> {
    let inputs = usize::from(inputs);
    let outputs = usize::from(outputs);
    if !(1..=MAX_AUDIO_CHANNELS).contains(&inputs)
        || !(1..=MAX_AUDIO_CHANNELS).contains(&outputs)
        || gains.len() != inputs * outputs
        || gains.iter().any(|gain| !gain.is_finite())
    {
        return Err(invalid(
            "matrix requires 1..=64 input/output channels and exactly one finite gain per connection",
        ));
    }
    Ok(())
}

fn process_known(
    inputs: usize,
    outputs: usize,
    gains: &[f32],
    input: &[f32],
    output: &mut [f32],
    identity: bool,
) -> Result<(), AudioError> {
    if !input.len().is_multiple_of(inputs)
        || !output.len().is_multiple_of(outputs)
        || input.len() / inputs != output.len() / outputs
    {
        return Err(invalid(
            "matrix input and output must contain the same number of complete frames",
        ));
    }
    if identity {
        output.copy_from_slice(input);
        return Ok(());
    }
    for (input, output) in input
        .chunks_exact(inputs)
        .zip(output.chunks_exact_mut(outputs))
    {
        mix_frame(inputs, gains, input, output);
    }
    Ok(())
}

fn identity_mismatches(inputs: usize, gains: &[f32]) -> usize {
    gains
        .iter()
        .enumerate()
        .filter(|(index, gain)| {
            **gain
                != if index / inputs == index % inputs {
                    1.0
                } else {
                    0.0
                }
        })
        .count()
}

fn mix_frame(inputs: usize, gains: &[f32], input: &[f32], output: &mut [f32]) {
    for (gains, sample) in gains.chunks_exact(inputs).zip(output) {
        *sample = gains
            .iter()
            .zip(input)
            .map(|(gain, sample)| gain * sample)
            .sum();
    }
}

fn speaker_gains(speaker: Speaker, source: &[Speaker], destination: &[Speaker]) -> [f32; 18] {
    use Speaker::*;
    let mut gains = [0.0; 18];
    let half = std::f32::consts::FRAC_1_SQRT_2;
    let stereo = |channels: &[Speaker]| {
        channels.len() == 2 && channels.contains(&FrontLeft) && channels.contains(&FrontRight)
    };
    let quad = source.len() == 4
        && source.contains(&FrontLeft)
        && source.contains(&FrontRight)
        && ((source.contains(&BackLeft) && source.contains(&BackRight))
            || (source.contains(&SideLeft) && source.contains(&SideRight)));
    if destination.contains(&FrontCenter)
        && destination
            .iter()
            .all(|speaker| matches!(speaker, FrontCenter | LowFrequency))
    {
        if speaker == LowFrequency {
            put(&mut gains, destination, LowFrequency, 1.0);
            return gains;
        }
        let mono = match speaker {
            FrontCenter => 1.0,
            _ if stereo(source) => 0.5,
            _ if quad => 0.25,
            FrontLeft | FrontRight => half,
            _ => 0.5,
        };
        put(&mut gains, destination, FrontCenter, mono);
    } else if quad && stereo(destination) {
        let left = matches!(speaker, FrontLeft | BackLeft | SideLeft);
        put(
            &mut gains,
            destination,
            if left { FrontLeft } else { FrontRight },
            0.5,
        );
    } else if source == [FrontCenter] && !destination.contains(&FrontCenter) {
        if !pair(&mut gains, destination, FrontLeft, FrontRight, 1.0) {
            for (gain, speaker) in gains.iter_mut().zip(destination) {
                if *speaker != LowFrequency {
                    *gain = 1.0;
                }
            }
        }
    } else {
        route(speaker, destination, &mut gains, 1.0);
    }
    gains
}

fn put(gains: &mut [f32; 18], destination: &[Speaker], speaker: Speaker, gain: f32) -> bool {
    if let Some(index) = destination
        .iter()
        .position(|candidate| *candidate == speaker)
    {
        gains[index] += gain;
        true
    } else {
        false
    }
}

fn pair(
    gains: &mut [f32; 18],
    destination: &[Speaker],
    left: Speaker,
    right: Speaker,
    gain: f32,
) -> bool {
    let a = put(gains, destination, left, gain);
    let b = put(gains, destination, right, gain);
    a || b
}

fn route(speaker: Speaker, destination: &[Speaker], gains: &mut [f32; 18], gain: f32) {
    use Speaker::*;
    if put(gains, destination, speaker, gain) {
        return;
    }
    let folded = gain * std::f32::consts::FRAC_1_SQRT_2;
    match speaker {
        FrontCenter => {
            pair(gains, destination, FrontLeft, FrontRight, folded);
        }
        BackLeft | SideLeft => {
            let alternate = if speaker == BackLeft {
                SideLeft
            } else {
                BackLeft
            };
            if !put(gains, destination, alternate, gain) {
                put(gains, destination, FrontLeft, folded);
            }
        }
        BackRight | SideRight => {
            let alternate = if speaker == BackRight {
                SideRight
            } else {
                BackRight
            };
            if !put(gains, destination, alternate, gain) {
                put(gains, destination, FrontRight, folded);
            }
        }
        BackCenter => {
            if !pair(gains, destination, BackLeft, BackRight, folded)
                && !pair(gains, destination, SideLeft, SideRight, folded)
            {
                pair(gains, destination, FrontLeft, FrontRight, gain * 0.5);
            }
        }
        FrontLeftOfCenter | TopFrontLeft => route(FrontLeft, destination, gains, folded),
        FrontRightOfCenter | TopFrontRight => route(FrontRight, destination, gains, folded),
        TopCenter | TopFrontCenter => route(FrontCenter, destination, gains, folded),
        TopBackLeft => route(BackLeft, destination, gains, folded),
        TopBackRight => route(BackRight, destination, gains, folded),
        TopBackCenter => route(BackCenter, destination, gains, folded),
        FrontLeft | FrontRight | LowFrequency => {}
    }
}

pub trait ChannelMixMatrixInternal {
    fn storage_bytes(&self) -> usize;
    fn process_frame(&self, input: &[f32], output: &mut [f32]);
    fn process_gains(
        input_channels: u16,
        output_channels: u16,
        gains: &[f32],
        input: &[f32],
        output: &mut [f32],
    ) -> Result<(), AudioError>;
}

impl ChannelMixMatrixInternal for ChannelMixMatrix {
    fn process_gains(
        input_channels: u16,
        output_channels: u16,
        gains: &[f32],
        input: &[f32],
        output: &mut [f32],
    ) -> Result<(), AudioError> {
        validate(input_channels, output_channels, gains)?;
        let inputs = usize::from(input_channels);
        let outputs = usize::from(output_channels);
        process_known(
            inputs,
            outputs,
            gains,
            input,
            output,
            inputs == outputs && identity_mismatches(inputs, gains) == 0,
        )
    }

    fn storage_bytes(&self) -> usize {
        self.gains.capacity() * size_of::<f32>()
    }

    fn process_frame(&self, input: &[f32], output: &mut [f32]) {
        debug_assert_eq!(input.len(), self.input_channels());
        debug_assert_eq!(output.len(), self.output_channels());
        if self.is_identity() {
            output.copy_from_slice(input);
        } else {
            mix_frame(self.input_channels(), &self.gains, input, output);
        }
    }
}
