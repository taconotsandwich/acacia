use super::*;

pub(super) struct ByteBudget {
    capacity: usize,
    available: Arc<Semaphore>,
}

impl ByteBudget {
    pub(super) fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            capacity,
            available: Arc::new(Semaphore::new(capacity)),
        })
    }

    pub(super) fn try_reserve(self: &Arc<Self>, bytes: usize) -> Option<ByteReservation> {
        if bytes > self.capacity {
            return None;
        }
        let permits = u32::try_from(bytes).ok()?;
        let permit = self
            .available
            .clone()
            .try_acquire_many_owned(permits)
            .ok()?;
        Some(ByteReservation { _permit: permit })
    }

    pub(super) async fn reserve(self: &Arc<Self>, bytes: usize) -> Option<ByteReservation> {
        if bytes > self.capacity {
            return None;
        }
        let permits = u32::try_from(bytes).ok()?;
        let permit = self
            .available
            .clone()
            .acquire_many_owned(permits)
            .await
            .ok()?;
        Some(ByteReservation { _permit: permit })
    }

    #[cfg(test)]
    pub(super) fn reserved_bytes(&self) -> usize {
        self.capacity - self.available.available_permits()
    }
}

pub(super) struct ByteReservation {
    _permit: OwnedSemaphorePermit,
}

pub(super) struct SendCmd {
    pub(super) channel: ChannelKind,
    pub(super) payload: Bytes,
    pub(super) _reservation: ByteReservation,
}

pub(super) struct ConnectionSender {
    pub(super) commands: FlumeSender<SendCmd>,
    pub(super) byte_budget: Arc<ByteBudget>,
    pub(super) shutdown: watch::Sender<bool>,
    pub(super) authenticated: Arc<AtomicBool>,
    pub(super) driver_finished: Option<mpsc::Receiver<()>>,
}

impl Drop for ConnectionSender {
    fn drop(&mut self) {
        self.shutdown.send_replace(true);
    }
}

pub(super) struct DriverCompletionGuard(pub(super) Option<mpsc::Sender<()>>);

impl Drop for DriverCompletionGuard {
    fn drop(&mut self) {
        if let Some(finished) = self.0.take() {
            let _ = finished.send(());
        }
    }
}

pub(super) fn shutdown_runtime_until(runtime: Runtime, deadline: Instant) {
    let (runtime_tx, runtime_rx) = mpsc::sync_channel::<Runtime>(1);
    let (finished_tx, finished_rx) = mpsc::channel();
    let worker = match std::thread::Builder::new()
        .name("Acacia QUIC shutdown".to_string())
        .spawn(move || {
            let Ok(runtime) = runtime_rx.recv() else {
                return;
            };
            runtime.shutdown_timeout(deadline.saturating_duration_since(Instant::now()));
            let _ = finished_tx.send(());
        }) {
        Ok(worker) => worker,
        Err(error) => {
            tracing::warn!(%error, "failed to start dedicated QUIC shutdown thread");
            runtime.shutdown_background();
            return;
        }
    };

    if let Err(error) = runtime_tx.send(runtime) {
        tracing::warn!("dedicated QUIC shutdown thread stopped before receiving the runtime");
        error.0.shutdown_background();
        let _ = worker.join();
        return;
    }

    match finished_rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(()) => {
            if worker.join().is_err() {
                tracing::warn!("dedicated QUIC shutdown thread panicked");
            }
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = worker.join();
            tracing::warn!("dedicated QUIC shutdown thread stopped without completion");
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            tracing::warn!("QUIC runtime exceeded the shared shutdown deadline");
        }
    }
}
