//! How much of the machine video decoding may take.
//!
//! A decoder is not one thread. `re_rav1d` defaults `n_threads` to zero, which
//! it reads as *every logical processor*, and it does that per decoder --
//! measured on a 27-processor host, one open decoder took the process from 2
//! threads to 29, and three took it to 83. libavcodec's default is the same
//! shape. That default is right for a command-line transcoder, which is the
//! only thing running; it is wrong for a game, which also renders, mixes, and
//! runs a job system on the same cores, and it is wrong per surface rather
//! than once.
//!
//! So the budget is stated in **decode threads**, not in surfaces, and both
//! numbers come out of one place:
//!
//! - [`DecodeBudget::threads_per_decoder`] is what a decoder is told it may
//!   create for itself, and it is fixed for the life of the budget. Fixed
//!   because no decoder here can be resized after it opens: rav1d takes
//!   `n_threads` at construction, and a share that shrank as surfaces appeared
//!   would have to tear live decoders down to apply.
//! - [`DecodeBudget::max_decoders`] bounds how many exist at once, so the total
//!   is the product rather than unbounded. Past it, opening a surface fails
//!   with [`VideoErrorCategory::Capacity`](crate::VideoErrorCategory::Capacity)
//!   and is retryable: another surface stopping is what frees the room.
//!
//! The budget belongs to a [`VideoState`](crate::VideoState) rather than to the
//! process, because the count it caps is a property of a document: a world is
//! what holds surfaces, and a cap shared between worlds would make one
//! document's video wall refuse another's. The thread share is sized from the
//! host either way, so two worlds that both play video do cost twice the
//! threads -- which is the editor previewing a game, where there really are two
//! players.
//!
//! Single-stream throughput is not what this protects. dav1d clears 1080p at
//! over 100 fps on one 2016 phone core, so one thread per decoder plays the
//! canonical profile with headroom; the threads are for latency and for 4K.
//! What it protects is the machine from being handed to video several times
//! over.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use super::VideoError;

/// How many OS threads one decoder may create for itself, not counting the
/// worker thread that drives it.
///
/// Never zero. Zero is what every decoder in this workspace reads as "take the
/// whole machine", so a type that cannot hold it is what stops a caller
/// reaching that default by leaving a field alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DecodeThreads(u32);

impl DecodeThreads {
    /// Clamped into range: zero becomes one, and anything above
    /// [`Self::MAX`] becomes `MAX`.
    pub fn new(threads: u32) -> Self {
        Self(threads.clamp(1, Self::MAX))
    }

    /// The count itself.
    pub fn get(self) -> u32 {
        self.0
    }

    /// rav1d validates `n_threads` against this and refuses above it, so a
    /// budget that offered more would fail at open rather than at reservation.
    pub const MAX: u32 = 256;
}

impl Default for DecodeThreads {
    /// One. A decoder that was never given a budget gets the smallest thing
    /// that works rather than the largest thing that fits.
    fn default() -> Self {
        Self(1)
    }
}

/// The decode threads one world is willing to spend, and what is spending
/// them.
///
/// Held behind an [`Arc`] because a [`DecodeLease`] outlives the call that took
/// it: a lease rides with the decoder it paid for, and returns its reservation
/// only once that decoder is gone.
#[derive(Debug)]
pub struct DecodeBudget {
    threads_per_decoder: DecodeThreads,
    live: AtomicU32,
}

impl DecodeBudget {
    /// How many decoders one world may have live at once, whatever the host.
    ///
    /// A fixed number rather than one derived from the core count, because what
    /// it bounds is not CPU -- [`Self::threads_per_decoder`] is what bounds
    /// that. It bounds the cost each decoder carries whether or not it is
    /// playing: a demuxer, a reference frame buffer, and a worker thread, none
    /// of which shrink on a small machine.
    ///
    /// Eight is past any authored document and short of a runaway. It is a
    /// stated limit rather than a tuned one, and Lane 9's contract is where it
    /// is published.
    pub const MAX_DECODERS: u32 = 8;

    /// How many decoders the thread budget is divided between.
    ///
    /// Smaller than [`Self::MAX_DECODERS`] on purpose. The share has to be
    /// fixed before any decoder opens -- rav1d takes `n_threads` at
    /// construction and cannot be resized -- so it is set for the case that
    /// happens rather than for the cap. Documents with more than four playing
    /// at once exist, and they oversubscribe by the difference rather than
    /// making every ordinary document decode on one thread.
    pub const SHARED_BETWEEN: u32 = 4;

    /// Size a budget for this host.
    ///
    /// Half the available parallelism, because video is one subsystem among
    /// several and the renderer and mixer are on the same cores. Divided again
    /// by [`Self::SHARED_BETWEEN`], so a handful of surfaces is what was
    /// budgeted rather than a multiple of it.
    pub fn for_host() -> Self {
        let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get() as u32);
        Self::with_threads(cores / 2, Self::SHARED_BETWEEN)
    }

    /// The budget a host with `video_threads` decode threads to spend gets,
    /// shared between `shared_between` decoders.
    ///
    /// Separate from [`Self::for_host`] so the arithmetic can be tested against
    /// core counts this machine does not have.
    pub fn with_threads(video_threads: u32, shared_between: u32) -> Self {
        Self {
            // The floor wins over the budget, deliberately: a decoder with no
            // thread is not a decoder, so a host too small to give each one a
            // thread oversubscribes rather than refusing to play.
            threads_per_decoder: DecodeThreads::new(video_threads / shared_between.max(1)),
            live: AtomicU32::new(0),
        }
    }

    /// What each decoder is told it may create.
    pub fn threads_per_decoder(&self) -> DecodeThreads {
        self.threads_per_decoder
    }

    /// How many decoders may be live at once.
    pub fn max_decoders(&self) -> u32 {
        Self::MAX_DECODERS
    }

    /// How many are live now.
    pub fn live_decoders(&self) -> u32 {
        self.live.load(Ordering::Relaxed)
    }

    /// Take room for one decoder, or say why there is none.
    ///
    /// The failure names both numbers rather than saying the budget is full,
    /// because the two are fixed differently -- one is the cap, the other is
    /// what the host could afford -- and a report that gave only the count
    /// would leave a game guessing which it had hit.
    pub fn reserve(self: &Arc<Self>) -> Result<DecodeLease, VideoError> {
        let mut live = self.live.load(Ordering::Relaxed);
        loop {
            if live >= Self::MAX_DECODERS {
                return Err(VideoError::Capacity(format!(
                    "{} video surfaces already decoding, at {} thread(s) each",
                    live,
                    self.threads_per_decoder.get()
                )));
            }
            match self.live.compare_exchange_weak(
                live,
                live + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    return Ok(DecodeLease {
                        budget: Arc::clone(self),
                        threads: self.threads_per_decoder,
                    });
                }
                Err(observed) => live = observed,
            }
        }
    }
}

/// One decoder's room in the budget, returned when this drops.
///
/// Carries the thread count rather than making the holder ask the budget again,
/// so what a decoder was opened with is what the lease says for as long as the
/// decoder lives, whatever the budget it came from goes on to say.
#[derive(Debug)]
pub struct DecodeLease {
    budget: Arc<DecodeBudget>,
    threads: DecodeThreads,
}

impl DecodeLease {
    /// What the decoder holding this lease may create for itself.
    pub fn threads(&self) -> DecodeThreads {
        self.threads
    }
}

impl Drop for DecodeLease {
    fn drop(&mut self) {
        self.budget.live.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
#[path = "../tests/decode/budget/mod.rs"]
mod tests;
