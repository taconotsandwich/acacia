use futures::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{
    Message,
    handshake::server::{ErrorResponse, Request, Response},
    protocol::{CloseFrame, WebSocketConfig, frame::coding::CloseCode},
};

use super::super::auth::AuthVerifierPool;
use super::*;
use crate::core::auth::AuthResult;
use crate::core::codec::{decode_authentication_frame, try_decode_frame};
use crate::core::error::DisconnectReason;

trait SocketIo: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> SocketIo for T {}
type Socket = WebSocketStream<Box<dyn SocketIo>>;

pub(super) async fn accept_loop(
    listener: TcpListener,
    config: Arc<WebSocketServerConfig>,
    authenticator: Arc<dyn AuthHandler>,
    verifier: AuthVerifierPool,
    inbound: flume::Sender<Inbound>,
    budget: Arc<ByteBudget>,
    mut stopped: watch::Receiver<bool>,
) {
    let pending = Arc::new(Semaphore::new(MAX_PENDING_HANDSHAKES));
    let connections = Arc::new(Semaphore::new(MAX_PEERS));
    let mut tasks = JoinSet::new();
    loop {
        tokio::select! {
            _ = stopped.changed() => break,
            Some(_) = tasks.join_next(), if !tasks.is_empty() => {},
            accepted = listener.accept() => {
                let Ok((stream, address)) = accepted else { break; };
                let Ok(pending) = pending.clone().try_acquire_owned() else { continue; };
                let config = config.clone();
                let authenticator = authenticator.clone();
                let verifier = verifier.clone();
                let connections = connections.clone();
                let inbound = inbound.clone();
                let budget = budget.clone();
                tasks.spawn(async move {
                    let authenticated = tokio::time::timeout(AUTH_TIMEOUT, async {
                        let socket = upgrade(stream, &config).await?;
                        authenticate(socket, address, connections, authenticator, verifier).await
                    }).await;
                    drop(pending);
                    if let Ok(Ok((socket, connection, client_data))) = authenticated {
                        drive(socket, address, connection, client_data, inbound, budget).await;
                    }
                });
            }
        }
    }
    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
}

async fn authenticate(
    mut socket: Socket,
    address: SocketAddr,
    connections: Arc<Semaphore>,
    authenticator: Arc<dyn AuthHandler>,
    verifier: AuthVerifierPool,
) -> Result<(Socket, OwnedSemaphorePermit, ClientData), ()> {
    let accepted = async {
        let Some(Ok(Message::Binary(bytes))) = socket.next().await else {
            return Err(CloseCode::Policy);
        };
        let ticket = decode_authentication_frame(bytes).map_err(|_| CloseCode::Policy)?;
        let connection = connections.try_acquire_owned().map_err(|_| CloseCode::Again)?;
        let result = verifier
            .submit(authenticator, address, ticket)
            .map_err(|_| CloseCode::Again)?
            .await
            .map_err(|_| CloseCode::Error)?;
        match result {
            AuthResult::Accept(client_data) => Ok((connection, client_data)),
            AuthResult::Reject(_) => Err(CloseCode::Policy),
        }
    }
    .await;
    match accepted {
        Ok((connection, client_data)) => Ok((socket, connection, client_data)),
        Err(code) => {
            let _ = tokio::time::timeout(
                Duration::from_millis(100),
                socket.close(Some(CloseFrame {
                    code,
                    reason: "connection rejected".into(),
                })),
            )
            .await;
            Err(())
        }
    }
}

async fn upgrade(stream: TcpStream, config: &WebSocketServerConfig) -> Result<Socket, ()> {
    let io: Box<dyn SocketIo> = match &config.security.kind {
        WebSocketSecurityKind::Tls(tls) => Box::new(
            tokio_rustls::TlsAcceptor::from(tls.clone())
                .accept(stream)
                .await
                .map_err(|_| ())?,
        ),
        WebSocketSecurityKind::TlsProxy | WebSocketSecurityKind::Loopback => Box::new(stream),
    };
    let callback = |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
        let origins = request.headers().get_all("origin");
        let origin = request.headers().get("origin");
        let allowed = origins.iter().count() <= 1
            && origin.is_none_or(|origin| {
                origin
                    .to_str()
                    .is_ok_and(|origin| config.origins.iter().any(|allowed| allowed == origin))
            });
        if request.uri().path() != config.path || request.uri().query().is_some() || !allowed {
            return Err(Response::builder()
                .status(403)
                .body(Some("WebSocket endpoint rejected".into()))
                .expect("valid HTTP rejection"));
        }
        Ok(response)
    };
    let limits = WebSocketConfig::default()
        .read_buffer_size(4096)
        .write_buffer_size(0)
        .max_write_buffer_size(MAX_TRANSPORT_FRAME_BYTES * 2)
        .max_message_size(Some(MAX_TRANSPORT_FRAME_BYTES))
        .max_frame_size(Some(MAX_TRANSPORT_FRAME_BYTES));
    tokio_tungstenite::accept_hdr_async_with_config(io, callback, Some(limits))
        .await
        .map_err(|_| ())
}

async fn drive(
    socket: Socket,
    address: SocketAddr,
    connection: OwnedSemaphorePermit,
    client_data: ClientData,
    inbound: flume::Sender<Inbound>,
    budget: Arc<ByteBudget>,
) {
    let conn = super::super::next_connection_id();
    let (sender, commands) = flume::bounded::<SendCommand>(1024);
    let (shutdown, mut stopped) = watch::channel(false);
    let peer = Peer {
        sender,
        shutdown,
        budget: ByteBudget::new(MAX_TRANSPORT_FRAME_BYTES),
        client_data: Some(client_data),
    };
    if inbound
        .send_async(Inbound {
            event: TransportEvent::Connected { conn, addr: address },
            accepted: Some(peer),
            _bytes: None,
            _connection: None,
        })
        .await
        .is_err()
    {
        return;
    }
    let (mut outgoing, mut incoming) = socket.split();
    let reason = loop {
        tokio::select! {
            _ = stopped.changed() => break DisconnectReason::LocalClose,
            command = commands.recv_async() => {
                let Ok(command) = command else { break DisconnectReason::LocalClose; };
                let sent = tokio::select! {
                    _ = stopped.changed() => break DisconnectReason::LocalClose,
                    result = outgoing.send(Message::Binary(command.payload)) => result,
                };
                if sent.is_err() { break DisconnectReason::Lost("WebSocket connection failed".into()); }
            }
            message = incoming.next() => {
                match message {
                    Some(Ok(Message::Binary(bytes))) => {
                        let mut framed = bytes.clone();
                        let valid = try_decode_frame(&mut framed).is_ok_and(|frame| frame.is_some_and(|frame| frame.header.channel == ChannelKind::ReliableOrdered) && framed.is_empty());
                        if !valid { break DisconnectReason::Lost("WebSocket connection failed".into()); }
                        let queued = tokio::select! {
                            _ = stopped.changed() => break DisconnectReason::LocalClose,
                            queued = queue_received(&inbound, &budget, conn, bytes) => queued,
                        };
                        if queued.is_none() { break DisconnectReason::Lost("WebSocket connection failed".into()); }
                    }
                    Some(Ok(Message::Ping(_))) => {
                        let flushed = tokio::select! {
                            _ = stopped.changed() => break DisconnectReason::LocalClose,
                            result = outgoing.flush() => result,
                        };
                        if flushed.is_err() { break DisconnectReason::Lost("WebSocket connection failed".into()); }
                    }
                    Some(Ok(Message::Pong(_))) => {},
                    Some(Ok(Message::Close(_))) | None => break DisconnectReason::RemoteClose,
                    _ => break DisconnectReason::Lost("invalid WebSocket message".into()),
                }
            }
        }
    };
    let code = if matches!(reason, DisconnectReason::Lost(_)) {
        CloseCode::Policy
    } else {
        CloseCode::Normal
    };
    let _ = tokio::time::timeout(
        Duration::from_millis(100),
        outgoing.send(Message::Close(Some(CloseFrame {
            code,
            reason: "connection closed".into(),
        }))),
    )
    .await;
    let _ = inbound
        .send_async(Inbound {
            event: TransportEvent::Disconnected { conn, reason },
            accepted: None,
            _bytes: None,
            _connection: Some(connection),
        })
        .await;
}

/// Queues a message for the engine, once it has taken enough of what all
/// peers sent for this one to fit. The peer's socket is not read meanwhile,
/// so a peer that sends faster than the engine takes is held back by its own
/// connection.
async fn queue_received(
    inbound: &flume::Sender<Inbound>,
    budget: &Arc<ByteBudget>,
    conn: u64,
    bytes: Bytes,
) -> Option<()> {
    let reservation = budget.reserve(bytes.len()).await?;
    let received = Inbound {
        event: TransportEvent::Received {
            conn,
            channel: ChannelKind::ReliableOrdered,
            bytes,
        },
        accepted: None,
        _bytes: Some(reservation),
        _connection: None,
    };
    inbound.send_async(received).await.ok()
}
