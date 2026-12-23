//! Opt-in runtime hook exposing remote TCP/WebSocket inspection (`--inspect`, or the launch value
//! `inspect.listen`; in a browser `inspect.connect`) without disturbing shipped release binaries or default runs.

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use acacia_app::{App, FrameDemand, LaunchValues, Plugin, Time};
    use acacia_ecs::{Phase, World};
    use acacia_inspection::{PlaySessionId, RemoteInspectConfig, RemoteInspectionServer};

    use crate::StartupError;
    use crate::launch::{INSPECT_LISTEN, INSPECT_TOKEN};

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
                    StartupError::record(app, format!("remote inspection bind failed: {err}"));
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

    /// Serve remote inspection on the address `inspect.listen` names, for the
    /// bearer of `inspect.token`. Without an address the player runs no server.
    pub(crate) fn install_from_boot(app: &mut App) {
        let config = {
            let values = app.world.resource::<LaunchValues>();
            RemoteInspectConfig::from_env(values.get(INSPECT_LISTEN), values.get(INSPECT_TOKEN))
        };
        match config {
            Ok(Some(config)) => {
                app.add_plugin(RemoteInspectionPlugin::with_config(config));
            }
            Ok(None) => {}
            Err(err) => StartupError::record(app, format!("invalid remote inspection config: {err}")),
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

/// The settings of remote inspection in a browser. They hold no browser state,
/// so the host test build compiles them too.
#[cfg(any(test, target_arch = "wasm32"))]
mod web_config {
    use acacia_app::LaunchValues;
    use acacia_inspection::InspectToken;

    use crate::launch::{INSPECT_CONNECT, INSPECT_TOKEN, launch_value};

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub(super) struct WebInspectConfig {
        pub(super) ws_url: String,
        pub(super) token: InspectToken,
    }

    /// The relay `inspect.connect` names, on the `host` the page came from by
    /// its `protocol`, and the bearer token `inspect.token` a client must show.
    /// `None` without an address.
    ///
    /// The address is a path and nothing more. Whoever wrote the link to the
    /// page chose it, and a link must not give the inspection of somebody's
    /// game to another machine. A page without a host is refused for the same
    /// reason: the first segment of the path would stand where the host does.
    pub(super) fn web_inspect_config(
        values: &LaunchValues,
        protocol: &str,
        host: &str,
    ) -> Result<Option<WebInspectConfig>, String> {
        let Some(path) = launch_value(values, INSPECT_CONNECT) else {
            return Ok(None);
        };
        if !path.starts_with('/') || path.starts_with("//") {
            return Err(format!(
                "`{INSPECT_CONNECT}` must be a path on the page's own host: it starts with one `/` and names no scheme \
                 and no host"
            ));
        }
        if host.is_empty() {
            return Err(format!("`{INSPECT_CONNECT}` needs a page that came from a host"));
        }
        let token = launch_value(values, INSPECT_TOKEN)
            .ok_or_else(|| format!("`{INSPECT_CONNECT}` needs `{INSPECT_TOKEN}`"))?;
        let token = InspectToken::from_hex(token).map_err(|err| format!("invalid remote inspection config: {err}"))?;
        let scheme = if protocol.eq_ignore_ascii_case("https:") {
            "wss"
        } else {
            "ws"
        };
        Ok(Some(WebInspectConfig {
            ws_url: format!("{scheme}://{host}{path}"),
            token,
        }))
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    use acacia_app::{App, FrameDemand, LaunchValues, Time};
    use acacia_ecs::{Phase, Resource, World};
    use acacia_inspection::remote::{decode_frame, encode_frame};
    use acacia_inspection::{
        InspectToken, InspectionRegistry, MAX_FRAME_BYTES, MAX_HANDSHAKE_FRAME_BYTES, PROTOCOL_VERSION, PlaySessionId,
        WireMessage,
    };
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;

    use super::web_config::{WebInspectConfig, web_inspect_config};
    use crate::launch::INSPECT_CONNECT;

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

    /// Serve remote inspection through the relay `inspect.connect` names on the
    /// page's own host, for the bearer of `inspect.token`. Without an address
    /// the player opens no connection.
    pub(crate) fn install_from_boot(app: &mut App) -> Result<(), String> {
        let Some(window) = web_sys::window() else {
            return Ok(());
        };
        let protocol = window.location().protocol().unwrap_or_default();
        let host = window.location().host().unwrap_or_default();
        let config = web_inspect_config(&app.world.resource::<LaunchValues>(), &protocol, &host)?;
        match config {
            Some(config) => install_web_inspect(app, config),
            None => Ok(()),
        }
    }

    fn install_web_inspect(app: &mut App, config: WebInspectConfig) -> Result<(), String> {
        let session = PlaySessionId::fresh();
        let inbound = Arc::new(Mutex::new(VecDeque::new()));
        let authenticated = Arc::new(Mutex::new(false));
        let demand = app.world.get_resource::<FrameDemand>().map(|d| d.clone());

        // The browser's error repeats the address, which is a launch value.
        let socket = web_sys::WebSocket::new(&config.ws_url)
            .map_err(|_| format!("the browser refused to open a WebSocket at `{INSPECT_CONNECT}`"))?;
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
}

#[cfg(target_arch = "wasm32")]
pub(crate) use wasm::install_from_boot;
