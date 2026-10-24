use super::InputResource;
use crate::{InputProvider, InputUser, InputUserError};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InputRumbleError {
    #[error(transparent)]
    User(#[from] InputUserError),
    #[error("rumble intensities must be finite and between zero and one")]
    InvalidIntensity,
}

impl InputResource {
    pub fn rumble(
        &mut self,
        user: InputUser,
        low: f32,
        high: f32,
        duration: Duration,
    ) -> Result<(), InputRumbleError> {
        self.user(user)?;
        if !(0.0..=1.0).contains(&low) || !(0.0..=1.0).contains(&high) {
            return Err(InputRumbleError::InvalidIntensity);
        }
        let devices = self.user(user)?.paired_devices().collect::<Vec<_>>();
        for device in devices {
            self.providers
                .set_haptics(device, low, high, duration.as_secs_f32());
        }
        Ok(())
    }

    pub fn stop_rumble(&mut self, user: InputUser) -> Result<(), InputUserError> {
        let devices = self.user(user)?.paired_devices().collect::<Vec<_>>();
        for device in devices {
            self.providers.stop_haptics(device);
        }
        Ok(())
    }
}
