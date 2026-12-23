//! Which buffer size a stream gets from a driver.

use cpal::{BufferSize, Error, ErrorKind, FrameCount};

/// How a driver's sizes step from its smallest to its largest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Steps {
    /// The driver names no step.
    Any,
    Linear(FrameCount),
    Doubling,
}

/// The buffer sizes a driver offers, in frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct BufferSizes {
    pub(super) min: FrameCount,
    pub(super) max: FrameCount,
    preferred: FrameCount,
    steps: Steps,
}

impl BufferSizes {
    /// The sizes behind the four numbers `getBufferSize` reports, or `None`
    /// when they leave no size to use.
    pub(super) fn from_driver(min: i32, max: i32, preferred: i32, granularity: i32) -> Option<Self> {
        let max = FrameCount::try_from(max).ok().filter(|max| *max > 0)?;
        let min = FrameCount::try_from(min).unwrap_or(0).clamp(1, max);
        Some(Self {
            min,
            max,
            preferred: FrameCount::try_from(preferred).unwrap_or(0).clamp(min, max),
            steps: match granularity {
                -1 => Steps::Doubling,
                step => FrameCount::try_from(step)
                    .ok()
                    .filter(|step| *step > 0)
                    .map_or(Steps::Any, Steps::Linear),
            },
        })
    }

    /// The size for a stream that asks for `requested` while the driver runs at
    /// `active`. All streams of a driver share its size.
    pub(super) fn choose(&self, requested: BufferSize, active: Option<FrameCount>) -> Result<FrameCount, Error> {
        match (requested, active) {
            (BufferSize::Default, active) => Ok(active.unwrap_or(self.preferred)),
            (BufferSize::Fixed(size), Some(active)) if size == active => Ok(size),
            (BufferSize::Fixed(size), Some(active)) => Err(unsupported(format!(
                "The ASIO driver is running with {active}-frame buffers and cannot also use {size}"
            ))),
            (BufferSize::Fixed(size), None) if self.offers(size) => Ok(size),
            (BufferSize::Fixed(size), None) => Err(unsupported(format!(
                "The ASIO driver offers no {size}-frame buffer between {} and {}",
                self.min, self.max
            ))),
        }
    }

    fn offers(&self, size: FrameCount) -> bool {
        let stepped = match self.steps {
            Steps::Any => true,
            Steps::Linear(step) => size.wrapping_sub(self.min).is_multiple_of(step),
            Steps::Doubling => size.is_multiple_of(self.min) && (size / self.min).is_power_of_two(),
        };
        size == self.preferred || (stepped && (self.min..=self.max).contains(&size))
    }
}

fn unsupported(message: String) -> Error {
    Error::with_message(ErrorKind::UnsupportedConfig, message)
}

#[cfg(test)]
#[path = "../../tests/backend/asio/buffer.rs"]
mod tests;
