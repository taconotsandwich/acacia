use std::cell::UnsafeCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::RcBlock;
use objc2::runtime::Bool;
use objc2_core_audio_types::{AudioBufferList, AudioTimeStamp};

use acacia_audio_core::memory::AudioMemoryInternal;

use super::framework::RenderHandler;

struct Callback<F, G> {
    busy: AtomicBool,
    render: UnsafeCell<F>,
    failure: G,
    _reservation: acacia_audio_core::memory::MemoryReservation,
}

// SAFETY: access to render requires acquiring busy. A concurrent or recursive
// invocation returns an error immediately; it never touches the UnsafeCell.
unsafe impl<F: Send, G: Send + Sync> Sync for Callback<F, G> {}

struct Guard<'a>(&'a AtomicBool);

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(crate) fn block<F, G>(
    render: F,
    failure: G,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<RcBlock<RenderHandler>, acacia_audio_core::AudioError>
where
    F: FnMut(&AudioTimeStamp, u32, NonNull<AudioBufferList>) -> Result<bool, ()> + Send + 'static,
    G: Fn() + Send + Sync + 'static,
{
    let reservation = memory.reserve(
        acacia_audio_core::AudioMemoryCategory::Streams,
        acacia_audio_core::memory::arc_storage_bytes::<Callback<F, G>>() as u64,
    )?;
    let callback = Arc::new(Callback {
        busy: AtomicBool::new(false),
        render: UnsafeCell::new(render),
        failure,
        _reservation: reservation,
    });
    super::storage::block(memory, |reservation| {
        move |silence: *mut Bool,
              timestamp: *const AudioTimeStamp,
              frames: u32,
              output: *mut AudioBufferList|
              -> i32 {
            let _reservation = &reservation;
            let result = catch_unwind(AssertUnwindSafe(|| {
                let output = NonNull::new(output).ok_or(())?;
                // SAFETY: PHASE supplies these pointers for the callback's
                // duration. Null arguments fail without reading or writing them.
                let silence = unsafe { silence.as_mut() }.ok_or(())?;
                // SAFETY: as above, for the timestamp PHASE passes by pointer.
                let timestamp = unsafe { timestamp.as_ref() }.ok_or(())?;
                callback
                    .busy
                    .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                    .map_err(|_| ())?;
                let _guard = Guard(&callback.busy);
                // SAFETY: this invocation exclusively owns the render closure.
                let render = unsafe { &mut *callback.render.get() };
                *silence = Bool::new(render(timestamp, frames, output)?);
                Ok::<(), ()>(())
            }));
            if matches!(result, Ok(Ok(()))) {
                0
            } else {
                // Failure only wakes the output owner; the supplied callback
                // must not allocate, block, or unwind on this render thread.
                (callback.failure)();
                -50 // kAudio_ParamError: PHASE must discard invalid output.
            }
        }
    })
}

#[cfg(test)]
#[path = "../../tests/output/phase/callback.rs"]
pub(crate) mod tests;
