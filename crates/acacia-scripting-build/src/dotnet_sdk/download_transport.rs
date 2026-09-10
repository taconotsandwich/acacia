use std::time::{Duration, Instant};

use ureq::unversioned::transport::{
    Buffers, ConnectionDetails, Connector, DefaultConnector, NextTimeout, Transport,
};

use super::DotnetSdkControl;

#[derive(Debug)]
pub(super) struct DownloadConnector(pub DotnetSdkControl);

impl Connector for DownloadConnector {
    type Out = DownloadTransport;

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        check(&self.0)?;
        let transport = DefaultConnector::default().connect(details, chained)?;
        check(&self.0)?;
        Ok(transport.map(|transport| DownloadTransport {
            transport,
            control: self.0.clone(),
        }))
    }
}

#[derive(Debug)]
pub(super) struct DownloadTransport {
    transport: Box<dyn Transport>,
    control: DotnetSdkControl,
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
                reason: timeout.reason,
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
