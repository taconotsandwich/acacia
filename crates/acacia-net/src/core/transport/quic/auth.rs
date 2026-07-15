use super::*;

struct AuthVerificationRequest {
    authenticator: Arc<dyn AuthHandler>,
    addr: SocketAddr,
    ticket: Zeroizing<Vec<u8>>,
    result: oneshot::Sender<AuthResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AuthVerifierSubmitError {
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
pub(super) struct AuthVerifierPool {
    requests: mpsc::SyncSender<AuthVerificationRequest>,
    #[cfg(test)]
    started_workers: Arc<AtomicUsize>,
}

impl AuthVerifierPool {
    pub(super) fn new(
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

    pub(super) fn submit(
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
    pub(super) fn started_workers(&self) -> usize {
        self.started_workers.load(Ordering::Acquire)
    }
}

pub(super) fn process_auth_verifier_pool() -> Result<AuthVerifierPool, String> {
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
pub(super) async fn authenticate_quic_client(
    connection: &quinn::Connection,
    credentials: &NetworkCredentials,
) -> Result<(), String> {
    tokio::time::timeout(AUTH_HANDSHAKE_TIMEOUT, async {
        let (mut send, mut receive) = connection
            .open_bi()
            .await
            .map_err(|error| format!("open authentication stream: {error}"))?;
        let ticket = credentials.as_join_ticket();
        let ticket_len = u16::try_from(ticket.len())
            .map_err(|_| "join ticket exceeds authentication frame length".to_string())?;
        let mut header = [0u8; AUTH_REQUEST_HEADER_BYTES];
        header[..4].copy_from_slice(&AUTH_PROTOCOL_MAGIC.to_be_bytes());
        header[4] = AUTH_PROTOCOL_VERSION;
        header[5] = JOIN_TICKET_CREDENTIAL_KIND;
        header[6..].copy_from_slice(&ticket_len.to_be_bytes());
        send.write_all(&header)
            .await
            .map_err(|error| format!("write authentication header: {error}"))?;
        send.write_all(ticket)
            .await
            .map_err(|error| format!("write join ticket: {error}"))?;
        send.finish()
            .map_err(|error| format!("finish authentication request: {error}"))?;

        let mut ack = [0u8; AUTH_ACK_BYTES];
        receive
            .read_exact(&mut ack)
            .await
            .map_err(|error| format!("read authentication response: {error}"))?;
        receive
            .read_to_end(0)
            .await
            .map_err(|error| format!("authentication response has trailing bytes: {error}"))?;
        if u32::from_be_bytes(ack[..4].try_into().expect("fixed auth ack")) != AUTH_PROTOCOL_MAGIC
            || ack[4] != AUTH_PROTOCOL_VERSION
        {
            return Err("invalid authentication response".into());
        }
        match ack[5] {
            AUTH_ACK_ACCEPTED => Ok(()),
            AUTH_ACK_REJECTED => Err("authentication rejected".into()),
            _ => Err("invalid authentication response status".into()),
        }
    })
    .await
    .map_err(|_| "authentication timed out".to_string())?
}

pub(super) async fn authenticate_quic_server(
    connection: &quinn::Connection,
    addr: SocketAddr,
    authenticator: &Arc<dyn AuthHandler>,
    verifier_pool: &AuthVerifierPool,
) -> Result<crate::core::auth::ClientData, String> {
    tokio::time::timeout(AUTH_HANDSHAKE_TIMEOUT, async {
        let (mut send, mut receive) = connection
            .accept_bi()
            .await
            .map_err(|error| format!("accept authentication stream: {error}"))?;
        let mut header = [0u8; AUTH_REQUEST_HEADER_BYTES];
        receive
            .read_exact(&mut header)
            .await
            .map_err(|error| format!("read authentication header: {error}"))?;
        if u32::from_be_bytes(header[..4].try_into().expect("fixed auth header"))
            != AUTH_PROTOCOL_MAGIC
            || header[4] != AUTH_PROTOCOL_VERSION
            || header[5] != JOIN_TICKET_CREDENTIAL_KIND
        {
            let _ = write_auth_ack(&mut send, AUTH_ACK_REJECTED).await;
            return Err("invalid authentication request".into());
        }
        let ticket_len = u16::from_be_bytes([header[6], header[7]]) as usize;
        if !(crate::core::join_ticket::MIN_JOIN_TICKET_BYTES
            ..=crate::core::join_ticket::MAX_JOIN_TICKET_BYTES)
            .contains(&ticket_len)
        {
            let _ = write_auth_ack(&mut send, AUTH_ACK_REJECTED).await;
            return Err("invalid join-ticket length".into());
        }
        let mut ticket = zeroize::Zeroizing::new(vec![0u8; ticket_len]);
        receive
            .read_exact(ticket.as_mut_slice())
            .await
            .map_err(|error| format!("read join ticket: {error}"))?;
        receive
            .read_to_end(0)
            .await
            .map_err(|error| format!("authentication request has trailing bytes: {error}"))?;
        // Synchronous user verification runs on one process-wide fixed pool.
        // The callback itself is non-cancellable, but stuck callbacks, queued
        // ticket memory, and worker count remain bounded across every
        // transport and restart. A timed-out queued request is skipped before
        // user code when a worker eventually reaches it.
        let auth_result = verifier_pool
            .submit(authenticator.clone(), addr, ticket)
            .map_err(|error| error.to_string())?
            .await
            .map_err(|_| "authentication verifier result was cancelled".to_string())?;
        match auth_result {
            AuthResult::Accept(client_data) => {
                write_auth_ack(&mut send, AUTH_ACK_ACCEPTED).await?;
                Ok(client_data)
            }
            AuthResult::Reject(reason) => {
                let _ = write_auth_ack(&mut send, AUTH_ACK_REJECTED).await;
                Err(reason.0)
            }
        }
    })
    .await
    .map_err(|_| "authentication timed out".to_string())?
}

async fn write_auth_ack(send: &mut quinn::SendStream, status: u8) -> Result<(), String> {
    let mut ack = [0u8; AUTH_ACK_BYTES];
    ack[..4].copy_from_slice(&AUTH_PROTOCOL_MAGIC.to_be_bytes());
    ack[4] = AUTH_PROTOCOL_VERSION;
    ack[5] = status;
    send.write_all(&ack)
        .await
        .map_err(|error| format!("write authentication response: {error}"))?;
    send.finish()
        .map_err(|error| format!("finish authentication response: {error}"))
}

pub(super) async fn resolve_auth_rejection_reason(
    connection: &quinn::Connection,
    fallback: &str,
) -> Option<String> {
    match tokio::time::timeout(Duration::from_secs(1), connection.closed()).await {
        Ok(quinn::ConnectionError::ApplicationClosed(close))
            if u64::from(close.error_code) == 1 =>
        {
            Some(truncate_reason(&close.reason))
        }
        _ if fallback == "authentication rejected" => Some(fallback.to_string()),
        _ => None,
    }
}
