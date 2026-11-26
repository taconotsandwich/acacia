use acacia_audio_core::{AudioError, ChannelMixMatrix};
use acacia_audio_spatial::MAX_LISTENERS;
use acacia_audio_spatial::OcclusionParams;
use acacia_audio_spatial::spatial::occlusion::OcclusionFilter;

/// Preserve independent acoustic paths until their decoded contributions are
/// summed. All storage is prepared on the control thread.
#[derive(Debug)]
pub(super) struct SoundfieldPaths {
    pub identity: ChannelMixMatrix,
    pub enabled: bool,
    selected: u8,
    params: [Option<OcclusionParams>; MAX_LISTENERS],
    filters: [OcclusionFilter; MAX_LISTENERS],
    matrices: [[f32; 18 * 4]; MAX_LISTENERS],
}

impl SoundfieldPaths {
    pub fn new() -> Result<Self, AudioError> {
        Ok(Self {
            identity: ChannelMixMatrix::new(
                4,
                4,
                vec![
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
                ],
            )?,
            enabled: false,
            selected: 0,
            params: [None; MAX_LISTENERS],
            filters: std::array::from_fn(|_| OcclusionFilter::default()),
            matrices: [[0.0; 18 * 4]; MAX_LISTENERS],
        })
    }

    pub fn configure(&mut self, params: &[Option<OcclusionParams>; MAX_LISTENERS], rate: u32) {
        for (index, param) in params.iter().enumerate() {
            if self.params[index].is_some() && param.is_none() {
                self.filters[index].reset();
            }
            self.filters[index].configure(param.unwrap_or_default(), rate);
        }
        self.params = *params;
    }

    pub fn select(&mut self, mask: u8) {
        for index in 0..MAX_LISTENERS {
            if mask & (1 << index) == 0 && self.selected & (1 << index) != 0 {
                self.filters[index].reset();
            }
        }
        self.selected = mask;
        self.enabled = self
            .params
            .iter()
            .enumerate()
            .any(|(index, param)| mask & (1 << index) != 0 && param.is_some());
        self.matrices.fill([0.0; 18 * 4]);
    }

    pub fn set_gain(&mut self, listener: usize, row: usize, column: usize, gain: f64) {
        self.matrices[listener][row * 4 + column] =
            gain.clamp(-f64::from(f32::MAX), f64::from(f32::MAX)) as f32;
    }

    pub fn decode(&mut self, input: &[f32], output: &mut Vec<f32>, channels: usize) {
        output.clear();
        output.resize(input.len() / 4 * channels, 0.0);
        for (input, output) in input
            .as_chunks::<4>()
            .0
            .iter()
            .zip(output.chunks_exact_mut(channels))
        {
            for index in 0..MAX_LISTENERS {
                if self.selected & (1 << index) == 0 {
                    continue;
                }
                let filtered: [f32; 4] = std::array::from_fn(|channel| {
                    if self.params[index].is_some() {
                        self.filters[index].process(input[channel], channel)
                    } else {
                        input[channel]
                    }
                });
                for (row, sample) in output.iter_mut().enumerate() {
                    let gains = &self.matrices[index][row * 4..row * 4 + 4];
                    *sample += gains.iter().zip(filtered).map(|(a, b)| a * b).sum::<f32>();
                }
            }
        }
    }

    pub fn reset(&mut self) {
        for filter in &mut self.filters {
            filter.reset();
        }
    }
}
