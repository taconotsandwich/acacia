use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemoryCategory};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use acacia_audio_mixer::input::ring::{CaptureShared, CaptureWriter};
use acacia_audio_mixer::input::timestamp::CaptureTimestamp;

/// A replacement stream borrows the same writer; stale callbacks and errors
/// cannot reach it after their port is retired. The callback only tries the lock.
pub(super) struct CapturePort {
    writer: Mutex<(CaptureWriter, u64)>,
    pub(super) shared: Arc<CaptureShared>,
    pub(super) format: acacia_audio_mixer::pcm::AudioPcmFormat,
    pub(super) source_channel: Option<u16>,
    pub(super) session: Arc<crate::session::Session>,
    active: AtomicU64,
    route_changed: AtomicU64,
    device_epoch: AtomicU64,
    next: AtomicU64,
    errors: crossbeam_channel::Sender<(u64, cpal::Error)>,
    pending_errors: crossbeam_channel::Receiver<(u64, cpal::Error)>,
    wake: crossbeam_channel::Sender<()>,
    _reservation: Option<MemoryReservation>,
}

impl CapturePort {
    test_access! {
        pub(super) fn new(
            writer: CaptureWriter,
            source_channel: Option<u16>,
            session: Arc<crate::session::Session>,
            wake: crossbeam_channel::Sender<()>,
        ) -> Result<Arc<Self>, AudioError> {
            let shared = writer.shared();
            // Admit the port and bounded slot array; crossbeam's private channel
            // bookkeeping is not part of this owned payload calculation.
            let bytes = size_of::<Self>()
                + size_of::<[std::sync::atomic::AtomicUsize; 2]>()
                + 8 * size_of::<(AtomicU64, (u64, cpal::Error))>();
            let reservation = shared
                .memory()
                .map(|memory| memory.reserve(AudioMemoryCategory::Streams, bytes as u64))
                .transpose()?;
            let (errors, pending_errors) = crossbeam_channel::bounded(8);
            Ok(Arc::new(Self {
                shared,
                format: writer.format(),
                source_channel,
                writer: Mutex::new((writer, session.capture_epoch())),
                device_epoch: AtomicU64::new(session.device_epoch()),
                session,
                active: AtomicU64::new(0),
                route_changed: AtomicU64::new(0),
                next: AtomicU64::new(1),
                errors,
                pending_errors,
                wake,
                _reservation: reservation,
            }))
        }
    }

    pub(super) fn next_id(&self) -> u64 {
        self.next
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(1).filter(|next| *next <= u64::MAX >> 2)
            })
            .expect("capture port identity space exhausted")
    }

    pub(super) fn activate(&self, id: u64, epoch: u64) {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        self.take_error();
        self.device_epoch.store(epoch, Ordering::Release);
        self.active.store(id << 2, Ordering::Release);
    }

    pub(super) fn retire(&self, id: u64) {
        let _writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = self
            .active
            .try_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                (active >> 2 == id).then_some(0)
            });
    }

    pub(super) fn invalidated(&self) -> bool {
        self.active.load(Ordering::Acquire) & 1 != 0
            || self.device_epoch() != self.session.device_epoch()
    }

    pub(super) fn device_epoch(&self) -> u64 {
        self.device_epoch.load(Ordering::Acquire)
    }

    pub(super) fn accepts(&self, id: u64) -> bool {
        self.active.load(Ordering::Acquire) == id << 2
            && self.device_epoch() == self.session.device_epoch()
            && !self.shared.suspended()
    }

    pub(super) fn terminal(&self) -> bool {
        self.active.load(Ordering::Acquire) & 2 != 0
    }

    pub(super) fn take_route_change(&self) -> bool {
        let id = self.route_changed.swap(0, Ordering::AcqRel);
        id != 0 && self.accepts(id)
    }

    /// Only the owner drains and formats errors; stale-device messages cannot
    /// close a replacement or release their storage on its data callback.
    pub(super) fn take_error(&self) -> Option<String> {
        let active = self.active.load(Ordering::Acquire) >> 2;
        let mut message = None;
        while let Ok((id, error)) = self.pending_errors.try_recv() {
            if id == active {
                message = Some(error.to_string());
            }
        }
        message
    }

    pub(super) fn write(&self, id: u64, samples: &[f32], timestamp: CaptureTimestamp) {
        if self.active.load(Ordering::Acquire) != id << 2
            || self.device_epoch() != self.session.device_epoch()
        {
            return;
        }
        let Ok(mut writer) = self.writer.try_lock() else {
            self.shared.report_discontinuity(true);
            return;
        };
        if self.active.load(Ordering::Acquire) != id << 2
            || self.device_epoch() != self.session.device_epoch()
        {
            return;
        }
        let (writer, epoch) = &mut *writer;
        super::write_capture_block(writer, &self.session, epoch, samples, timestamp);
    }

    pub(super) fn error(&self, id: u64, error: cpal::Error) {
        if self.active.load(Ordering::Acquire) >> 2 != id
            || self.device_epoch() != self.session.device_epoch()
        {
            return;
        }
        if crate::output::requires_rebuild(error.kind()) {
            let flag =
                if error.kind() == cpal::ErrorKind::StreamInvalidated || self.session.suspended() {
                    1
                } else {
                    2
                };
            // Compare both identity and failure bits. Only the first failure
            // from the active stream wakes recovery; later old errors are inert.
            if self
                .active
                .compare_exchange(id << 2, id << 2 | flag, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                let _ = self.errors.try_send((id, error));
                let _ = self.wake.try_send(());
            }
        } else {
            if error.kind() == cpal::ErrorKind::DeviceChanged {
                self.route_changed.fetch_max(id, Ordering::Release);
                let _ = self.wake.try_send(());
            }
            super::handle_stream_notice(&self.shared, error);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/input/native_port.rs"]
pub(crate) mod tests;
