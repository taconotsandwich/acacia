use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, DefaultConnector, NextTimeout, Transport,
};

use super::DotnetSdkControl;

#[derive(Debug)]
pub(super) struct DownloadConnector {
    pub(super) control: DotnetSdkControl,
    pub(super) body_idle: BodyIdleTimeout,
}

impl Connector for DownloadConnector {
    type Out = DownloadTransport;

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        check(&self.control)?;
        let transport = DefaultConnector::default().connect(details, chained)?;
        check(&self.control)?;
        Ok(transport.map(|transport| DownloadTransport {
            transport,
            control: self.control.clone(),
            body_idle: self.body_idle.clone(),
        }))
    }
}

/// The longest wait for more response body bytes.
///
/// ureq measures its receive-body timeout from the response headers, as a
/// budget for the whole body, so the download sets none and its transport
/// bounds each body wait by this instead. Without that timeout ureq gives
/// header and body waits the same global deadline, so the download arms this
/// once the response headers are in.
#[derive(Clone, Debug)]
pub(super) struct BodyIdleTimeout {
    idle: Duration,
    armed: Arc<AtomicBool>,
}

impl BodyIdleTimeout {
    pub(super) fn new(idle: Duration) -> Self {
        Self {
            idle,
            armed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Marks every later wait as a wait for body bytes.
    pub(super) fn arm(&self) {
        self.armed.store(true, Ordering::Release);
    }

    /// Keeps ureq's deadline for header waits and for body waits it ends
    /// within the idle timeout. A longer body wait gets the idle timeout, and
    /// a stall in it reports `RecvBody`.
    fn bound(&self, timeout: NextTimeout) -> NextTimeout {
        if !self.armed.load(Ordering::Acquire) || *timeout.after <= self.idle {
            return timeout;
        }
        NextTimeout {
            after: self.idle.into(),
            reason: ureq::Timeout::RecvBody,
            ..timeout
        }
    }
}

#[derive(Debug)]
pub(super) struct DownloadTransport {
    transport: Box<dyn Transport>,
    control: DotnetSdkControl,
    body_idle: BodyIdleTimeout,
}

impl Transport for DownloadTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.transport.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        check(&self.control)?;
        self.transport.transmit_output(amount, timeout)?;
        check(&self.control)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        let timeout = self.body_idle.bound(timeout);
        let started = Instant::now();
        loop {
            check(&self.control)?;
            let remaining = timeout.after.saturating_sub(started.elapsed());
            if remaining.is_zero() {
                return Err(ureq::Error::Timeout(timeout.reason));
            }
            // A socket read that timed out consumed no bytes. Retry that read,
            // keeping the same connection, HTTP parser, and absolute budget.
            let poll = NextTimeout {
                after: remaining.min(Duration::from_millis(100)).into(),
                ..timeout
            };
            match self.transport.await_input(poll) {
                Err(ureq::Error::Timeout(_)) => {}
                result => return result,
            }
        }
    }

    fn is_open(&mut self) -> bool {
        self.control.check().is_ok() && self.transport.is_open()
    }

    fn is_tls(&self) -> bool {
        self.transport.is_tls()
    }
}

fn check(control: &DotnetSdkControl) -> Result<(), ureq::Error> {
    control
        .check()
        .map_err(|error| ureq::Error::Io(std::io::Error::other(error)))
}
