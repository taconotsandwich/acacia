use std::ffi::CString;
use std::io::{self, Cursor, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use pulseaudio::protocol::{
    self, AuthParams, AuthReply, Command, DESCRIPTOR_SIZE, MAX_VERSION, Prop, Props, SetClientNameReply,
    SubscriptionEvent, SubscriptionEventFacility, SubscriptionEventType, SubscriptionMask,
};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_millis(500);
const MAX_CONTROL_PACKET: usize = 65_536;

pub(super) enum PulseOutcome {
    Idle,
    Event,
    Disconnected,
}

pub(super) struct PulseSubscriber {
    socket: UnixStream,
    version: u16,
    header: [u8; DESCRIPTOR_SIZE],
    header_filled: usize,
    payload: Vec<u8>,
    payload_filled: usize,
    payload_expected: Option<usize>,
}

pub(super) fn resolve_socket_path(enable_servers: bool, socket_override: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = socket_override {
        return path.exists().then(|| path.to_path_buf());
    }
    if !enable_servers {
        return None;
    }
    pulseaudio::socket_path_from_env()
}

pub(super) fn socket_exists(enable_servers: bool, socket_override: Option<&Path>) -> bool {
    resolve_socket_path(enable_servers, socket_override).is_some()
}

pub(super) const fn should_wake_for_event(event: SubscriptionEvent) -> bool {
    matches!(
        (event.event_facility, event.event_type),
        (
            SubscriptionEventFacility::Sink | SubscriptionEventFacility::Source | SubscriptionEventFacility::Card,
            SubscriptionEventType::New | SubscriptionEventType::Removed,
        ) | (
            SubscriptionEventFacility::Server,
            SubscriptionEventType::Changed | SubscriptionEventType::New | SubscriptionEventType::Removed,
        )
    )
}

fn read_packet(socket: &mut UnixStream) -> Result<Vec<u8>, ()> {
    let mut header = [0u8; DESCRIPTOR_SIZE];
    socket.read_exact(&mut header).map_err(|_| ())?;
    let desc = protocol::read_descriptor(&mut &header[..]).map_err(|_| ())?;
    let len = usize::try_from(desc.length).map_err(|_| ())?;
    if len > MAX_CONTROL_PACKET {
        return Err(());
    }
    let mut payload = vec![0u8; len];
    socket.read_exact(&mut payload).map_err(|_| ())?;
    let mut packet = Vec::with_capacity(DESCRIPTOR_SIZE + len);
    packet.extend_from_slice(&header);
    packet.extend_from_slice(&payload);
    Ok(packet)
}

impl PulseSubscriber {
    pub(super) fn connect(stopping: &AtomicBool, socket_override: Option<&Path>) -> Option<Self> {
        if stopping.load(Ordering::Acquire) {
            return None;
        }
        let path = resolve_socket_path(true, socket_override)?;
        let mut socket = UnixStream::connect(path).ok()?;
        socket.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).ok()?;
        socket.set_write_timeout(Some(HANDSHAKE_TIMEOUT)).ok()?;
        let cookie = pulseaudio::cookie_path_from_env()
            .and_then(|cookie_path| std::fs::read(cookie_path).ok())
            .unwrap_or_default();
        let auth = AuthParams {
            version: MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            cookie,
        };
        protocol::write_command_message(&mut socket, 0, &Command::Auth(auth), MAX_VERSION).ok()?;
        socket.flush().ok()?;
        if stopping.load(Ordering::Acquire) {
            return None;
        }
        let auth_packet = read_packet(&mut socket).ok()?;
        let (seq, auth_reply) =
            protocol::read_reply_message::<AuthReply>(&mut Cursor::new(auth_packet), MAX_VERSION).ok()?;
        if seq != 0 {
            return None;
        }
        let version = MAX_VERSION.min(auth_reply.version);

        let mut props = Props::new();
        props.set(Prop::ApplicationName, CString::new("acacia-audio-devices").ok()?);
        protocol::write_command_message(&mut socket, 1, &Command::SetClientName(props), version).ok()?;
        socket.flush().ok()?;
        if stopping.load(Ordering::Acquire) {
            return None;
        }
        let name_packet = read_packet(&mut socket).ok()?;
        let (seq, _) =
            protocol::read_reply_message::<SetClientNameReply>(&mut Cursor::new(name_packet), version).ok()?;
        if seq != 1 {
            return None;
        }

        let mask =
            SubscriptionMask::SINK | SubscriptionMask::SOURCE | SubscriptionMask::SERVER | SubscriptionMask::CARD;
        protocol::write_command_message(&mut socket, 2, &Command::Subscribe(mask), version).ok()?;
        socket.flush().ok()?;
        if stopping.load(Ordering::Acquire) {
            return None;
        }
        let ack_packet = read_packet(&mut socket).ok()?;
        if protocol::read_ack_message(&mut Cursor::new(ack_packet)).ok()? != 2 {
            return None;
        }

        socket.set_read_timeout(None).ok()?;
        socket.set_write_timeout(None).ok()?;
        socket.set_nonblocking(true).ok()?;
        Some(Self {
            socket,
            version,
            header: [0u8; DESCRIPTOR_SIZE],
            header_filled: 0,
            payload: Vec::new(),
            payload_filled: 0,
            payload_expected: None,
        })
    }

    pub(super) fn as_raw_fd(&self) -> RawFd {
        self.socket.as_raw_fd()
    }

    pub(super) fn drain(&mut self) -> PulseOutcome {
        let mut saw_event = false;
        loop {
            if let Some(expected) = self.payload_expected {
                match self.socket.read(&mut self.payload[self.payload_filled..expected]) {
                    Ok(0) => return PulseOutcome::Disconnected,
                    Ok(n) => {
                        self.payload_filled += n;
                        if self.payload_filled == expected {
                            if let Ok((_, Command::SubscribeEvent(event))) =
                                Command::read_tag_prefixed(&mut Cursor::new(&self.payload[..expected]), self.version)
                                && should_wake_for_event(event)
                            {
                                saw_event = true;
                            }
                            self.header_filled = 0;
                            self.payload_filled = 0;
                            self.payload_expected = None;
                        }
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => return PulseOutcome::Disconnected,
                }
            } else {
                match self.socket.read(&mut self.header[self.header_filled..DESCRIPTOR_SIZE]) {
                    Ok(0) => return PulseOutcome::Disconnected,
                    Ok(n) => {
                        self.header_filled += n;
                        if self.header_filled == DESCRIPTOR_SIZE {
                            let Ok(desc) = protocol::read_descriptor(&mut &self.header[..]) else {
                                return PulseOutcome::Disconnected;
                            };
                            let Ok(len) = usize::try_from(desc.length) else {
                                return PulseOutcome::Disconnected;
                            };
                            if len > MAX_CONTROL_PACKET {
                                return PulseOutcome::Disconnected;
                            }
                            if len == 0 {
                                self.header_filled = 0;
                            } else {
                                self.payload.resize(len, 0);
                                self.payload_filled = 0;
                                self.payload_expected = Some(len);
                            }
                        }
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => return PulseOutcome::Disconnected,
                }
            }
        }
        if saw_event {
            PulseOutcome::Event
        } else {
            PulseOutcome::Idle
        }
    }
}
