use super::*;

impl QuicTransport {
    /// Locally-bound socket address.
    pub fn local_addr(&self) -> Result<SocketAddr, TransportError> {
        self.endpoint
            .local_addr()
            .map_err(|e| TransportError::Other(format!("local_addr: {e}")))
    }

    pub(crate) fn take_client_data(&mut self, conn: QuicConnId) -> Option<ClientData> {
        self.authenticated_clients.remove(&conn)
    }

    fn runtime(&self) -> &Runtime {
        self.runtime
            .as_ref()
            .expect("QUIC runtime is available before transport teardown")
    }

    pub(super) fn retire_sender(&mut self, mut sender: ConnectionSender) {
        sender.shutdown.send_replace(true);
        if let Some(driver_finished) = sender.driver_finished.take() {
            self.retiring_drivers.push(driver_finished);
        }
    }

    pub(super) fn retire_connection(&mut self, conn: QuicConnId) {
        if let Some(sender) = self.senders.remove(&conn) {
            self.retire_sender(sender);
        }
    }

    pub(super) fn reap_retiring_drivers(&mut self) {
        self.retiring_drivers.retain(|driver_finished| {
            matches!(driver_finished.try_recv(), Err(mpsc::TryRecvError::Empty))
        });
    }

    pub(super) fn wait_for_retiring_drivers(&mut self, deadline: Instant) {
        let drivers = std::mem::take(&mut self.retiring_drivers);
        let driver_count = drivers.len();
        if driver_count == 0 {
            return;
        }

        for (index, driver_finished) in drivers.into_iter().enumerate() {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                tracing::warn!(
                    pending = driver_count - index,
                    "QUIC connection drivers exceeded the shared shutdown deadline"
                );
                return;
            };
            match driver_finished.recv_timeout(remaining) {
                Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    tracing::warn!(
                        pending = driver_count - index,
                        "QUIC connection drivers exceeded the shared shutdown deadline"
                    );
                    return;
                }
            }
        }
    }

    /// Initiate an outbound connection. Returns the local `QuicConnId`.
    pub(super) fn do_connect(&mut self, peer: SocketAddr) -> Result<QuicConnId, TransportError> {
        let credentials = self.client_credentials.clone().ok_or_else(|| {
            TransportError::Other(
                "QUIC client credentials required; configure an explicit join ticket".into(),
            )
        })?;
        let conn_id = next_conn_id();
        let endpoint = self.endpoint.clone();
        let inbound_tx = self.inbound_tx.clone();
        let inbound_byte_budget = self.inbound_byte_budget.clone();
        let server_name = self
            .server_name
            .clone()
            .unwrap_or_else(|| peer.ip().to_string());
        let (cmd_tx, cmd_rx) = flume::bounded::<SendCmd>(1024);
        let (shutdown, _) = watch::channel(false);
        let (driver_finished_tx, driver_finished_rx) = mpsc::channel();
        let authenticated = Arc::new(AtomicBool::new(false));
        self.senders.insert(
            conn_id,
            ConnectionSender {
                commands: cmd_tx,
                byte_budget: ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION),
                shutdown: shutdown.clone(),
                authenticated: authenticated.clone(),
                driver_finished: Some(driver_finished_rx),
            },
        );

        self.runtime().spawn(async move {
            let _driver_completion = DriverCompletionGuard(Some(driver_finished_tx));
            let connecting = match endpoint.connect(peer, &server_name) {
                Ok(connecting) => connecting,
                Err(e) => {
                    let _ = inbound_tx
                        .send_async(QueuedInboundEvent::lifecycle(
                            TransportEvent::Disconnected {
                                conn: conn_id,
                                reason: DisconnectReason::Lost(format!("connect error: {e}")),
                            },
                        ))
                        .await;
                    return;
                }
            };
            let mut shutdown_rx = shutdown.subscribe();
            let conn = tokio::select! {
                biased;
                _ = wait_for_shutdown(&mut shutdown_rx) => {
                    let _ = inbound_tx
                        .send_async(QueuedInboundEvent::lifecycle(
                            TransportEvent::Disconnected {
                                conn: conn_id,
                                reason: DisconnectReason::LocalClose,
                            },
                        ))
                        .await;
                    return;
                }
                result = connecting => match result {
                    Ok(conn) => conn,
                    Err(e) => {
                        let _ = inbound_tx
                            .send_async(QueuedInboundEvent::lifecycle(
                                TransportEvent::Disconnected {
                                    conn: conn_id,
                                    reason: DisconnectReason::Lost(format!(
                                        "connect failed: {e}"
                                    )),
                                },
                            ))
                            .await;
                        return;
                    }
                }
            };
            let auth_result = tokio::select! {
                biased;
                _ = wait_for_shutdown(&mut shutdown_rx) => {
                    conn.close(0u32.into(), b"local close");
                    let _ = inbound_tx
                        .send_async(QueuedInboundEvent::lifecycle(
                            TransportEvent::Disconnected {
                                conn: conn_id,
                                reason: DisconnectReason::LocalClose,
                            },
                        ))
                        .await;
                    return;
                }
                result = authenticate_quic_client(&conn, &credentials) => result,
            };
            if let Err(error) = auth_result {
                let reason = match resolve_auth_rejection_reason(&conn, &error).await {
                    Some(reason) => DisconnectReason::AuthRejected(reason),
                    None => DisconnectReason::Lost(error),
                };
                conn.close(0u32.into(), b"authentication failed");
                let _ = inbound_tx
                    .send_async(QueuedInboundEvent::lifecycle(
                        TransportEvent::Disconnected {
                            conn: conn_id,
                            reason,
                        },
                    ))
                    .await;
                return;
            }
            authenticated.store(true, Ordering::Release);
            if inbound_tx
                .send_async(QueuedInboundEvent::lifecycle(TransportEvent::Connected {
                    conn: conn_id,
                    addr: peer,
                }))
                .await
                .is_err()
            {
                conn.close(0u32.into(), b"client transport stopped");
                return;
            }
            drive_connection(
                conn_id,
                conn,
                cmd_rx,
                inbound_tx,
                inbound_byte_budget,
                shutdown,
            )
            .await;
        });

        Ok(conn_id)
    }

    pub(super) fn spawn_acceptor(
        &mut self,
        admission_limits: ServerAdmissionLimits,
        verifier_pool: AuthVerifierPool,
    ) {
        let endpoint = self.endpoint.clone();
        let inbound_tx = self.inbound_tx.clone();
        let inbound_byte_budget = self.inbound_byte_budget.clone();
        let auth = self
            .auth_handler
            .clone()
            .expect("server transport construction requires an authenticator");
        let pending_handshakes = Arc::new(Semaphore::new(admission_limits.pending_handshakes));
        let active_connections = Arc::new(Semaphore::new(admission_limits.active_connections));
        let admission_last_warn: LastWarn = Arc::new(Mutex::new(None));
        let accepted_publications = Arc::new(Semaphore::new(admission_limits.sender_queue));

        self.runtime().spawn(async move {
            loop {
                let incoming = match endpoint.accept().await {
                    Some(i) => i,
                    None => break,
                };
                let pending_permit = match pending_handshakes.clone().try_acquire_owned() {
                    Ok(permit) => permit,
                    Err(_) => {
                        if take_warning_slot(&admission_last_warn, ADMISSION_OVERFLOW_WARN_INTERVAL)
                        {
                            tracing::warn!(
                                target: "acacia_net::transport",
                                remote = %incoming.remote_address(),
                                limit = admission_limits.pending_handshakes,
                                "refusing QUIC connection: handshake capacity reached"
                            );
                        }
                        incoming.refuse();
                        continue;
                    }
                };
                let inbound_tx = inbound_tx.clone();
                let inbound_byte_budget = inbound_byte_budget.clone();
                let auth = auth.clone();
                let verifier_pool = verifier_pool.clone();
                let active_connections = active_connections.clone();
                let accepted_publications = accepted_publications.clone();
                let admission_last_warn = admission_last_warn.clone();
                tokio::spawn(async move {
                    match incoming.await {
                        Ok(conn) => {
                            let addr = conn.remote_address();
                            let active_permit = match active_connections.try_acquire_owned() {
                                Ok(permit) => permit,
                                Err(_) => {
                                    if take_warning_slot(
                                        &admission_last_warn,
                                        ADMISSION_OVERFLOW_WARN_INTERVAL,
                                    ) {
                                        tracing::warn!(
                                            target: "acacia_net::transport",
                                            remote = %addr,
                                            limit = admission_limits.active_connections,
                                            "closing QUIC connection: active capacity reached"
                                        );
                                    }
                                    conn.close(SERVER_BUSY_CLOSE_CODE.into(), SERVER_BUSY_REASON);
                                    return;
                                }
                            };
                            let client_data =
                                match authenticate_quic_server(&conn, addr, &auth, &verifier_pool)
                                    .await
                                {
                                    Ok(client_data) => client_data,
                                    Err(reason) => {
                                        let truncated = truncate_reason(reason.as_bytes());
                                        tracing::info!(
                                            target: "acacia_net",
                                            "auth rejected {}: {}",
                                            addr,
                                            truncated
                                        );
                                        conn.close(1u32.into(), truncated.as_bytes());
                                        return;
                                    }
                                };
                            // The handshake/admission permit covers TLS and
                            // the complete bounded application auth exchange.
                            drop(pending_permit);
                            let conn_id = next_conn_id();
                            let (cmd_tx, cmd_rx) = flume::bounded::<SendCmd>(1024);
                            let (shutdown, _) = watch::channel(false);
                            let (driver_finished_tx, driver_finished_rx) = mpsc::channel();
                            let _driver_completion =
                                DriverCompletionGuard(Some(driver_finished_tx));
                            let connection_sender = ConnectionSender {
                                commands: cmd_tx,
                                byte_budget: ByteBudget::new(OUTBOUND_BYTE_BUDGET_PER_CONNECTION),
                                shutdown: shutdown.clone(),
                                authenticated: Arc::new(AtomicBool::new(true)),
                                driver_finished: Some(driver_finished_rx),
                            };
                            let publication_permit = match accepted_publications.try_acquire_owned()
                            {
                                Ok(permit) => permit,
                                Err(_) => {
                                    if take_warning_slot(
                                        &admission_last_warn,
                                        ADMISSION_OVERFLOW_WARN_INTERVAL,
                                    ) {
                                        tracing::warn!(
                                            target: "acacia_net::transport",
                                            remote = %addr,
                                            limit = admission_limits.sender_queue,
                                            "closing QUIC connection: sender publication queue full"
                                        );
                                    }
                                    conn.close(SERVER_BUSY_CLOSE_CODE.into(), SERVER_BUSY_REASON);
                                    return;
                                }
                            };
                            if inbound_tx
                                .send_async(QueuedInboundEvent::accepted(
                                    conn_id,
                                    addr,
                                    connection_sender,
                                    client_data,
                                    publication_permit,
                                ))
                                .await
                                .is_err()
                            {
                                conn.close(0u32.into(), b"server transport stopped");
                                return;
                            }
                            drive_connection(
                                conn_id,
                                conn,
                                cmd_rx,
                                inbound_tx,
                                inbound_byte_budget,
                                shutdown,
                            )
                            .await;
                            drop(active_permit);
                        }
                        Err(e) => {
                            drop(pending_permit);
                            tracing::warn!("incoming handshake failed: {e}");
                        }
                    }
                });
            }
        });
    }
}
