//! A connector whose transports bound every socket wait by an idle timeout.
//!
//! ureq measures its send-body and receive-body timeouts from the end of the
//! preceding phase, as budgets for the whole body, so a transfer that keeps
//! moving bytes would still fail once the budget ran out. The action-cache
//! agent sets neither and puts this connector at the end of its chain: each
//! wait gets at most the idle timeout, so only a transfer that stalls times
//! out.

use ureq::Timeout;
use ureq::unversioned::transport::time::Duration;
use ureq::unversioned::transport::{Buffers, ConnectionDetails, Connector, NextTimeout, Transport};

/// Wraps each transport the connectors before it in the chain produce.
#[derive(Debug)]
pub(super) struct IdleTimeoutConnector(pub(super) std::time::Duration);

impl Connector<Box<dyn Transport>> for IdleTimeoutConnector {
    type Out = IdleTimeoutTransport;

    fn connect(
        &self,
        _details: &ConnectionDetails<'_>,
        chained: Option<Box<dyn Transport>>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        Ok(chained.map(|inner| IdleTimeoutTransport {
            inner,
            idle: Duration::Exact(self.0),
        }))
    }
}

#[derive(Debug)]
pub(super) struct IdleTimeoutTransport {
    inner: Box<dyn Transport>,
    idle: Duration,
}

impl IdleTimeoutTransport {
    /// Keeps ureq's deadline when it comes within the idle timeout. A longer
    /// wait, which every body wait is, gets the idle timeout instead, and a
    /// stall in it reports `phase`.
    fn bound(&self, timeout: NextTimeout, phase: Timeout) -> NextTimeout {
        if timeout.after <= self.idle {
            timeout
        } else {
            NextTimeout {
                after: self.idle,
                reason: phase,
                ..timeout
            }
        }
    }
}

impl Transport for IdleTimeoutTransport {
    fn buffers(&mut self) -> &mut dyn Buffers {
        self.inner.buffers()
    }

    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), ureq::Error> {
        let timeout = self.bound(timeout, Timeout::SendBody);
        self.inner.transmit_output(amount, timeout)
    }

    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, ureq::Error> {
        let timeout = self.bound(timeout, Timeout::RecvBody);
        self.inner.await_input(timeout)
    }

    fn is_open(&mut self) -> bool {
        self.inner.is_open()
    }

    fn is_tls(&self) -> bool {
        self.inner.is_tls()
    }
}
