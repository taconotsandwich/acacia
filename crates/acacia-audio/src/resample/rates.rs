#[derive(Clone, Copy)]
pub(crate) enum SourceRates<'a> {
    Constant(f64),
    PerFrame(&'a [f64]),
}

impl From<f64> for SourceRates<'_> {
    fn from(value: f64) -> Self {
        Self::Constant(value)
    }
}

impl SourceRates<'_> {
    pub(crate) fn input_frames(self, frames: usize, phase: f64, output_rate: u32) -> usize {
        if let Self::Constant(rate) = self {
            return super::streaming_input_frames(frames, phase, rate, output_rate);
        }
        let mut position = phase;
        let mut required = 0;
        for frame in 0..frames {
            let rate = self.at(frame);
            if rate == 0.0 {
                required = required.max(
                    (position.floor() as usize).saturating_add(super::MAX_FILTER_LOOKAHEAD + 1),
                );
            }
            required = required.max(super::streaming_input_frames(
                1,
                position,
                rate,
                output_rate,
            ));
            position = position.floor()
                + super::snap_source_frame(position.fract() + rate / f64::from(output_rate));
        }
        required
    }

    pub(super) fn constant(self) -> Option<f64> {
        match self {
            Self::Constant(value) => Some(value),
            Self::PerFrame(_) => None,
        }
    }

    pub(super) fn at(self, frame: usize) -> f64 {
        match self {
            Self::Constant(value) => value,
            Self::PerFrame(values) => values[frame],
        }
    }

    pub(super) fn valid(self, frames: usize) -> bool {
        let valid = |value: f64| value.is_finite() && value > 0.0;
        match self {
            Self::Constant(value) => valid(value),
            Self::PerFrame(values) => values
                .iter()
                .take(frames)
                .all(|value| value.is_finite() && *value >= 0.0),
        }
    }

    pub(super) fn output_frames(
        self,
        input: usize,
        phase: f64,
        output_rate: u32,
        limit: usize,
    ) -> usize {
        match self {
            Self::Constant(rate) => (((input as f64 - phase) / (rate / f64::from(output_rate)))
                .ceil() as usize)
                .min(limit),
            Self::PerFrame(values) => values.len().min(limit),
        }
    }
}
