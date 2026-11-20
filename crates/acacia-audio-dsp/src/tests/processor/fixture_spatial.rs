use super::{Counters, spatial_descriptor};
use crate::processor::NativeSpatializerFactory;
use std::sync::Arc;

pub fn spatial_factory(counters: &Arc<Counters>) -> NativeSpatializerFactory {
    // SAFETY: the descriptor outlives the call, and the callbacks above follow
    // the SDK contract.
    unsafe {
        NativeSpatializerFactory::from_descriptor(
            "native spatial",
            &spatial_descriptor(counters),
            &acacia_audio_core::AudioMemory::default(),
        )
    }
    .unwrap()
}
