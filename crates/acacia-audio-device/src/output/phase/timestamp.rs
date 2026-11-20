use std::time::Duration;

use mach2::mach_time::{mach_absolute_time, mach_timebase_info, mach_timebase_info_data_t};
use objc2_core_audio_types::{AudioTimeStamp, AudioTimeStampFlags};

pub(crate) struct HostTime {
    numerator: u32,
    denominator: u32,
}

impl HostTime {
    test_access! {
        pub(crate) fn new() -> Result<Self, String> {
            let mut timebase = mach_timebase_info_data_t { numer: 0, denom: 0 };
            // SAFETY: the kernel fills this owned, properly aligned C structure.
            if unsafe { mach_timebase_info(&mut timebase) } != 0 || timebase.denom == 0 {
                return Err("PHASE host timebase is unavailable".into());
            }
            Ok(Self {
                numerator: timebase.numer,
                denominator: timebase.denom,
            })
        }
    }

    pub(crate) fn delay(&self, timestamp: &AudioTimeStamp) -> Duration {
        if !timestamp
            .mFlags
            .contains(AudioTimeStampFlags::HostTimeValid)
        {
            return Duration::ZERO;
        }
        // PHASE timestamps the HAL render boundary, not mixer sample time.
        // Saturation handles timestamps already reached by this invocation.
        // SAFETY: mach_absolute_time reads the host clock and has no preconditions.
        let now = unsafe { mach_absolute_time() };
        self.between(now, timestamp.mHostTime)
    }

    fn between(&self, now: u64, output: u64) -> Duration {
        let nanos = u128::from(output.saturating_sub(now)) * u128::from(self.numerator)
            / u128::from(self.denominator);
        Duration::from_nanos(nanos.min(u128::from(u64::MAX)) as u64)
    }
}

#[cfg(test)]
#[path = "../../tests/output/phase/timestamp.rs"]
pub(crate) mod tests;
