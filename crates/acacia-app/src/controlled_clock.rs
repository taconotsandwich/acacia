use crate::{App, Time};
use acacia_ecs::FixedTimestep;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum ControlledClockError {
    #[error("controlled runtime frame delta must be finite and between 0.00001 and 0.1 seconds, found {value}")]
    InvalidFrameDelta { value: f32 },
    #[error("controlled runtime fixed delta must be finite and between 0.00001 and 0.1 seconds, found {value}")]
    InvalidFixedDelta { value: f32 },
}

/// Clock overrides for a controlled runtime session.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ControlledClock {
    /// Variable delta consumed by `Time` and the fixed-update accumulator.
    pub frame_delta_secs: f32,
    /// Override the authored fixed interval. `None` retains the project rate.
    pub fixed_delta_secs: Option<f32>,
}

impl ControlledClock {
    pub fn validate(self) -> Result<(), ControlledClockError> {
        if !self.frame_delta_secs.is_finite() || !(1.0e-5..=0.1).contains(&self.frame_delta_secs) {
            return Err(ControlledClockError::InvalidFrameDelta {
                value: self.frame_delta_secs,
            });
        }
        if let Some(value) = self.fixed_delta_secs
            && (!value.is_finite() || !(1.0e-5..=0.1).contains(&value))
        {
            return Err(ControlledClockError::InvalidFixedDelta { value });
        }
        Ok(())
    }
}

impl ControlledClock {
    pub fn install(self, app: &mut App) -> Result<(), ControlledClockError> {
        self.validate()?;
        if app.world.get_resource::<Time>().is_none() {
            app.world.insert_resource(Time::new());
        }
        if app.world.get_resource::<FixedTimestep>().is_none() {
            app.world.insert_resource(FixedTimestep::new());
        }
        let fixed = app.world.resource_mut::<FixedTimestep>();
        if let Some(delta) = self.fixed_delta_secs {
            fixed.fixed_delta_secs = delta;
        }
        fixed.delta_secs = 0.0;
        fixed.accumulator = 0.0;
        Ok(())
    }

    pub fn advance(self, app: &mut App) {
        app.world
            .resource_mut::<Time>()
            .advance_seconds_before_schedule(self.frame_delta_secs);
        let game_delta_secs = app.world.resource::<Time>().delta_secs();
        app.world.resource_mut::<FixedTimestep>().delta_secs = game_delta_secs;
    }
}

#[cfg(test)]
#[path = "tests/controlled_clock.rs"]
mod tests;
