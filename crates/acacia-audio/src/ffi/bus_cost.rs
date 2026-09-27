use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{FfiAudioBusCpuCost, StatusCode};

use crate::{AudioError, BusId};

/// Bus wall time per processing block, exclusive and inclusive of upstream work.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_cost(
    bus: u32,
    out: Out<'_, FfiAudioBusCpuCost>,
) -> StatusCode {
    let result = super::mixer::read(|mixer| {
        let cost = mixer
            .bus(BusId(bus))
            .ok_or_else(|| AudioError::InvalidBus(bus.to_string()))?
            .cost();
        Ok(FfiAudioBusCpuCost {
            exclusive_avg_micros: cost.exclusive.avg_micros,
            exclusive_max_micros: cost.exclusive.max_micros,
            inclusive_avg_micros: cost.inclusive.avg_micros,
            inclusive_max_micros: cost.inclusive.max_micros,
        })
    });
    super::value::write(out, result)
}
