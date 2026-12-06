//! Opt-in runtime hook exposing remote TCP/WebSocket inspection (`--inspect` /
//! `ACACIA_INSPECT_LISTEN`) without disturbing shipped release binaries or default runs.

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::ffi::OsString;

    use acacia_app::{App, FrameDemand, Plugin, Time};
    use acacia_ecs::{Phase, World};
    use acacia_inspection::{PlaySessionId, RemoteInspectConfig, RemoteInspectionServer, parse_inspect_arg};

    use crate::{EnvOverrides, StartupFailure};

    /// Installs [`RemoteInspectionServer`] and its `EarlyUpdate` frame drain when explicitly configured.
    #[derive(Clone, Debug, Default)]
    pub struct RemoteInspectionPlugin {
        config: Option<RemoteInspectConfig>,
    }

    impl RemoteInspectionPlugin {
        /// Create an inert plugin unless `config` is `Some`.
        pub fn new(config: Option<RemoteInspectConfig>) -> Self {
            Self { config }
        }

        /// Create a plugin bound to `config`.
        pub fn with_config(config: RemoteInspectConfig) -> Self {
            Self { config: Some(config) }
        }
    }

    impl Plugin for RemoteInspectionPlugin {
        fn build(&self, app: &mut App) {
            let Some(config) = self.config.clone() else {
                return;
            };
            let session = PlaySessionId::fresh();
            let server = match RemoteInspectionServer::bind_from_world(config, session, &app.world) {
                Ok(server) => server,
                Err(err) => {
                    StartupFailure::record(app, format!("remote inspection bind failed: {err}"));
                    return;
                }
            };
            let announcement = server.endpoint_announcement();
            tracing::info!("{announcement}");
            eprintln!("{announcement}");

            if let Some(demand) = app.world.get_resource::<FrameDemand>().map(|d| d.clone()) {
                server.attach_frame_demand(demand);
            }
            let shutdown_server = server.clone();
            app.add_resource(server);
            app.add_shutdown_hook("remote-inspection", move |_| {
                shutdown_server.shutdown();
                Ok(())
            });
            app.add_exclusive_system(Phase::EarlyUpdate, drain_remote_inspection_system);
        }
    }

    pub(super) fn drain_remote_inspection_system(world: &mut World) {
        let Some(server) = world.get_resource::<RemoteInspectionServer>().map(|s| s.clone()) else {
            return;
        };
        let frame = world.get_resource::<Time>().map_or(0, |time| time.frame_count());
        server.drain(world, frame);
    }

    /// Resolve `--inspect [addr:port]` from CLI arguments or `ACACIA_INSPECT_LISTEN` in `overrides`,
    /// returning `Ok(None)` when unconfigured.
    pub(crate) fn resolve_inspect_config(
        overrides: &EnvOverrides,
        args: impl IntoIterator<Item = OsString>,
    ) -> Result<Option<RemoteInspectConfig>, String> {
        let cli_spec = parse_inspect_from_args(args);
        let listen_raw = cli_spec.as_deref().or(overrides.inspect_listen.as_deref());
        let Some(listen_raw) = listen_raw else {
            return Ok(None);
        };
        let listen_addr = parse_inspect_arg(Some(listen_raw)).map_err(|err| err.to_string())?;
        let token = match overrides.inspect_token.as_deref() {
            Some(hex) => acacia_inspection::InspectToken::from_hex(hex).map_err(|err| err.to_string())?,
            None => acacia_inspection::InspectToken::generate(),
        };
        Ok(Some(RemoteInspectConfig::new(listen_addr, token)))
    }

    pub(crate) fn parse_inspect_from_args(args: impl IntoIterator<Item = OsString>) -> Option<String> {
        let mut iter = args.into_iter().skip(1).peekable();
        while let Some(arg) = iter.next() {
            let text = arg.to_string_lossy();
            if let Some(value) = text.strip_prefix("--inspect=") {
                let trimmed = value.trim();
                return Some(if trimmed.is_empty() {
                    "127.0.0.1:0".to_owned()
                } else {
                    trimmed.to_owned()
                });
            }
            if text == "--inspect" {
                if let Some(candidate) = iter.peek() {
                    let s = candidate.to_string_lossy();
                    if !s.starts_with('-') && !s.trim().is_empty() {
                        return Some(s.trim().to_owned());
                    }
                }
                return Some("127.0.0.1:0".to_owned());
            }
        }
        None
    }

    pub(crate) fn install_from_boot(app: &mut App, overrides: &EnvOverrides) {
        match resolve_inspect_config(overrides, std::env::args_os()) {
            Ok(Some(config)) => {
                app.add_plugin(RemoteInspectionPlugin::with_config(config));
            }
            Ok(None) => {}
            Err(err) => StartupFailure::record(app, format!("invalid remote inspection config: {err}")),
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/inspect_remote.rs"]
mod tests;

#[cfg(not(target_arch = "wasm32"))]
pub use native::RemoteInspectionPlugin;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::install_from_boot;

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use acacia_app::{App, FrameDemand, Time};
    use acacia_ecs::{Phase, Resource, World};
    use acacia_inspection::remote::{decode_frame, encode_frame};
    use acacia_inspection::{
        InspectToken, InspectionRegistry, MAX_FRAME_BYTES, MAX_HANDSHAKE_FRAME_BYTES, PROTOCOL_VERSION, PlaySessionId,
        WireMessage,
    };
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(crate) struct WebInspectConfig {
        pub(crate) ws_url: String,
        pub(crate) token: InspectToken,
    }

    struct ActiveWebSocket {
        socket: web_sys::WebSocket,
        _on_message: Closure<dyn FnMut(web_sys::MessageEvent)>,
        _on_error: Closure<dyn FnMut(web_sys::ErrorEvent)>,
        _on_close: Closure<dyn FnMut(web_sys::CloseEvent)>,
    }

    thread_local! {
        static ACTIVE_SOCKET: RefCell<Option<ActiveWebSocket>> = const { RefCell::new(None) };
    }

    #[derive(Clone)]
    struct WebInspectState {
        session: PlaySessionId,
        token: InspectToken,
        authenticated: Arc<Mutex<bool>>,
        inbound: Arc<Mutex<VecDeque<WireMessage>>>,
    }

    impl Resource for WebInspectState {}

    pub(crate) fn install_from_web_location(app: &mut App) -> Result<(), String> {
        let Some(window) = web_sys::window() else {
            return Ok(());
        };
        let search = window.location().search().unwrap_or_default();
        let protocol = window.location().protocol().unwrap_or_else(|_| "http:".to_owned());
        let host = window.location().host().unwrap_or_default();
        let Some(config) = parse_web_inspect_query(&search, &protocol, &host)? else {
            return Ok(());
        };
        install_web_inspect(app, config)
    }

    fn install_web_inspect(app: &mut App, config: WebInspectConfig) -> Result<(), String> {
        let session = PlaySessionId::fresh();
        let inbound = Arc::new(Mutex::new(VecDeque::new()));
        let authenticated = Arc::new(Mutex::new(false));
        let demand = app.world.get_resource::<FrameDemand>().map(|d| d.clone());

        let socket = web_sys::WebSocket::new(&config.ws_url)
            .map_err(|err| format!("failed to open inspect WebSocket {}: {err:?}", config.ws_url))?;
        socket.set_binary_type(web_sys::BinaryType::Arraybuffer);

        let msg_inbound = Arc::clone(&inbound);
        let msg_auth = Arc::clone(&authenticated);
        let msg_demand = demand.clone();
        let on_message = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
            let Ok(buffer) = event.data().dyn_into::<js_sys::ArrayBuffer>() else {
                return;
            };
            let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
            let is_auth = *msg_auth.lock().unwrap_or_else(|e| e.into_inner());
            let limit = if is_auth {
                MAX_FRAME_BYTES
            } else {
                MAX_HANDSHAKE_FRAME_BYTES
            };
            if let Ok(msg) = decode_frame(&bytes, limit) {
                msg_inbound.lock().unwrap_or_else(|e| e.into_inner()).push_back(msg);
                if let Some(d) = msg_demand.as_ref() {
                    d.request_update();
                }
            }
        });
        let on_error = Closure::<dyn FnMut(web_sys::ErrorEvent)>::new(move |err: web_sys::ErrorEvent| {
            tracing::warn!("remote inspect WebSocket error: {:?}", err.message());
        });
        let close_auth = Arc::clone(&authenticated);
        let on_close = Closure::<dyn FnMut(web_sys::CloseEvent)>::new(move |_ev: web_sys::CloseEvent| {
            *close_auth.lock().unwrap_or_else(|e| e.into_inner()) = false;
        });

        socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        socket.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        socket.set_onclose(Some(on_close.as_ref().unchecked_ref()));

        ACTIVE_SOCKET.with(|slot| {
            *slot.borrow_mut() = Some(ActiveWebSocket {
                socket,
                _on_message: on_message,
                _on_error: on_error,
                _on_close: on_close,
            });
        });

        let registry = InspectionRegistry::from_world(&app.world);
        registry.prepare(app);

        app.add_resource(WebInspectState {
            session,
            token: config.token,
            authenticated,
            inbound,
        });
        app.add_exclusive_system(Phase::EarlyUpdate, drain_web_inspect_system);
        Ok(())
    }

    fn drain_web_inspect_system(world: &mut World) {
        let Some(state) = world.get_resource::<WebInspectState>().map(|s| s.clone()) else {
            return;
        };
        let messages: Vec<WireMessage> = state
            .inbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect();
        if messages.is_empty() {
            return;
        }
        let frame = world.get_resource::<Time>().map_or(0, |time| time.frame_count());
        let registry = InspectionRegistry::from_world(world);
        for msg in messages {
            let reply = match msg {
                WireMessage::ClientHello {
                    protocol_version,
                    token,
                } => {
                    let valid = protocol_version == PROTOCOL_VERSION && state.token.verify(&token);
                    *state.authenticated.lock().unwrap_or_else(|e| e.into_inner()) = valid;
                    if valid {
                        WireMessage::ServerHello {
                            protocol_version: PROTOCOL_VERSION,
                            session: state.session,
                        }
                    } else {
                        WireMessage::AuthRejected {
                            reason: "invalid protocol version or bearer token".to_owned(),
                        }
                    }
                }
                WireMessage::Ping { seq } => WireMessage::Pong { seq },
                WireMessage::Capture { seq, request } => {
                    if *state.authenticated.lock().unwrap_or_else(|e| e.into_inner()) {
                        WireMessage::Reply {
                            seq,
                            reply: registry.answer_capture(Some(state.session), frame, request, world),
                        }
                    } else {
                        WireMessage::AuthRejected {
                            reason: "unauthenticated capture request".to_owned(),
                        }
                    }
                }
                WireMessage::Command { seq, request } => {
                    if *state.authenticated.lock().unwrap_or_else(|e| e.into_inner()) {
                        WireMessage::Reply {
                            seq,
                            reply: registry.answer_command(Some(state.session), frame, request, world),
                        }
                    } else {
                        WireMessage::AuthRejected {
                            reason: "unauthenticated command request".to_owned(),
                        }
                    }
                }
                _ => continue,
            };
            send_web_wire_message(&reply);
        }
    }

    fn send_web_wire_message(msg: &WireMessage) {
        let Ok(bytes) = encode_frame(msg) else {
            return;
        };
        ACTIVE_SOCKET.with(|slot| {
            if let Some(active) = slot.borrow().as_ref() {
                let _ = active.socket.send_with_u8_array(&bytes);
            }
        });
    }

    pub(crate) fn parse_web_inspect_query(
        search: &str,
        protocol: &str,
        host: &str,
    ) -> Result<Option<WebInspectConfig>, String> {
        let query = search.strip_prefix('?').unwrap_or(search);
        if query.trim().is_empty() {
            return Ok(None);
        }
        let mut ws_spec = None;
        let mut token_spec = None;
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (key, val) = pair.split_once('=').unwrap_or((pair, ""));
            let decoded_val = decode_query_component(val)?;
            match key {
                "inspect_ws" => ws_spec = Some(decoded_val),
                "inspect_token" => token_spec = Some(decoded_val),
                _ => {}
            }
        }
        let Some(raw_ws) = ws_spec.filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let raw_token = token_spec
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "inspect_ws query param requires inspect_token".to_owned())?;
        let token = InspectToken::from_hex(&raw_token).map_err(|err| err.to_string())?;
        let ws_url = if raw_ws.starts_with('/') {
            let ws_scheme = if protocol.eq_ignore_ascii_case("https:") {
                "wss"
            } else {
                "ws"
            };
            format!("{ws_scheme}://{host}{raw_ws}")
        } else {
            raw_ws
        };
        Ok(Some(WebInspectConfig { ws_url, token }))
    }

    fn decode_query_component(raw: &str) -> Result<String, String> {
        let bytes = raw.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'+' => {
                    out.push(b' ');
                    i += 1;
                }
                b'%' => {
                    let hi = bytes.get(i + 1).copied().and_then(hex_nibble);
                    let lo = bytes.get(i + 2).copied().and_then(hex_nibble);
                    match (hi, lo) {
                        (Some(h), Some(l)) => {
                            out.push((h << 4) | l);
                            i += 3;
                        }
                        _ => return Err("invalid percent-encoding in inspect query parameter".to_owned()),
                    }
                }
                b => {
                    out.push(b);
                    i += 1;
                }
            }
        }
        String::from_utf8(out).map_err(|err| err.to_string())
    }

    fn hex_nibble(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) use wasm::install_from_web_location;
