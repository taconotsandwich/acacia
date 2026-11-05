use crate::core::auth::{AuthHandler, AuthResult};
use std::net::SocketAddr;
#[cfg(test)]
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

const AUTH_VERIFIER_WORKERS: usize = 4;
const AUTH_VERIFIER_QUEUE_CAPACITY: usize = 64;

struct AuthVerificationRequest {
    authenticator: Arc<dyn AuthHandler>,
    addr: SocketAddr,
    ticket: Zeroizing<Vec<u8>>,
    result: oneshot::Sender<AuthResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthVerifierSubmitError {
    Saturated,
    Unavailable,
}

impl std::fmt::Display for AuthVerifierSubmitError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Saturated => "authentication verifier capacity reached",
            Self::Unavailable => "authentication verifier pool unavailable",
        })
    }
}

#[derive(Clone)]
pub(crate) struct AuthVerifierPool {
    requests: mpsc::SyncSender<AuthVerificationRequest>,
    #[cfg(test)]
    started_workers: Arc<AtomicUsize>,
}

impl AuthVerifierPool {
    pub(crate) fn new(
        worker_count: usize,
        queue_capacity: usize,
        thread_name: &str,
    ) -> Result<Self, String> {
        if worker_count == 0 || queue_capacity == 0 {
            return Err("authentication verifier limits must be non-zero".to_string());
        }

        let (requests, request_rx) = mpsc::sync_channel(queue_capacity);
        let request_rx = Arc::new(Mutex::new(request_rx));
        #[cfg(test)]
        let started_workers = Arc::new(AtomicUsize::new(0));
        for index in 0..worker_count {
            let request_rx = request_rx.clone();
            #[cfg(test)]
            let worker_counter = started_workers.clone();
            std::thread::Builder::new()
                .name(format!("{thread_name} {index}"))
                .spawn(move || {
                    #[cfg(test)]
                    worker_counter.fetch_add(1, Ordering::Release);
                    loop {
                        let request = request_rx
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .recv();
                        let Ok(request): Result<AuthVerificationRequest, _> = request else {
                            return;
                        };
                        if request.result.is_closed() {
                            continue;
                        }
                        let result = request
                            .authenticator
                            .authorize(request.addr, request.ticket.as_slice());
                        let _ = request.result.send(result);
                    }
                })
                .map_err(|error| format!("start authentication verifier worker: {error}"))?;
        }

        Ok(Self {
            requests,
            #[cfg(test)]
            started_workers,
        })
    }

    pub(crate) fn submit(
        &self,
        authenticator: Arc<dyn AuthHandler>,
        addr: SocketAddr,
        ticket: Zeroizing<Vec<u8>>,
    ) -> Result<oneshot::Receiver<AuthResult>, AuthVerifierSubmitError> {
        let (result, receiver) = oneshot::channel();
        let request = AuthVerificationRequest {
            authenticator,
            addr,
            ticket,
            result,
        };
        match self.requests.try_send(request) {
            Ok(()) => Ok(receiver),
            Err(mpsc::TrySendError::Full(_)) => Err(AuthVerifierSubmitError::Saturated),
            Err(mpsc::TrySendError::Disconnected(_)) => Err(AuthVerifierSubmitError::Unavailable),
        }
    }

    #[cfg(test)]
    pub(crate) fn started_workers(&self) -> usize {
        self.started_workers.load(Ordering::Acquire)
    }
}

pub(crate) fn process_auth_verifier_pool() -> Result<AuthVerifierPool, String> {
    static POOL: OnceLock<Result<AuthVerifierPool, String>> = OnceLock::new();
    POOL.get_or_init(|| {
        AuthVerifierPool::new(
            AUTH_VERIFIER_WORKERS,
            AUTH_VERIFIER_QUEUE_CAPACITY,
            "Acacia auth verifier",
        )
    })
    .clone()
}
