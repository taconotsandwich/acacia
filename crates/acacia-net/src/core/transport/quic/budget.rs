use super::*;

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
