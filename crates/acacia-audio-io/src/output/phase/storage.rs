use block2::{IntoBlock, RcBlock, StackBlock};
use objc2::encode::{EncodeArguments, EncodeReturn};

use acacia_audio_core::memory::{AudioMemoryInternal, MemoryReservation};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

pub(super) fn block<'f, A, R, C>(
    memory: &AudioMemory,
    make: impl FnOnce(MemoryReservation) -> C,
) -> Result<RcBlock<C::Dyn>, AudioError>
where
    A: EncodeArguments,
    R: EncodeReturn,
    C: IntoBlock<'f, A, R>,
{
    // RcBlock copies exactly StackBlock::SIZE bytes to the heap. Retaining an
    // existing heap block only increments its reference count. The closure must
    // retain this ticket so the final framework release owns its lifetime.
    let reservation = memory.reserve(
        AudioMemoryCategory::Streams,
        std::mem::size_of::<StackBlock<'f, A, R, C>>() as u64,
    )?;
    Ok(RcBlock::new(make(reservation)))
}

#[cfg(test)]
#[path = "../../tests/output/phase/storage.rs"]
pub(crate) mod tests;
