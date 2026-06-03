//! The `NetPlugin` builder and `build(&mut App)` entry point.
//!
//! Per-direction declarations at plugin construction. Outbound returns a
//! typed `Sender<T>`; inbound becomes a per-`T` `NetInbox<T>` resource.
//!
//! On `build`:
//!   - construct the transport (or use the one passed in)
//!   - spawn the network thread (or install the same-thread pumper)
//!   - register `Net` as a resource
//!   - register each declared `Sender<T>` as a resource
//!   - register each declared `NetInbox<T>` as a resource (replaces
//!     `add_event::<NetIncoming<T>>` per IMPLEMENTATION NOTE in
//!     `core/message.rs`)
//!   - if `feature = "tap"`: register `RawTap` as a resource
//!   - register `NetEvent` with `app.add_event::<NetEvent>()`
//!   - install two systems:
//!       * `EarlyUpdate` -> `"net_drain"`: drain inbound into inbox queues
//!         and emit `NetEvent` lifecycle events.
//!       * `LateUpdate`  -> `"net_flush"`: tick the runtime to push any
//!         engine-thread-enqueued sends onto the wire.

use std::any::TypeId;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

use acacia_app::{App, Plugin};
use acacia_ecs::{Phase, ResMut};

use crate::core::auth::{AcceptAll, AuthHandler};
use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
use crate::core::message::{NetInbox, NetMessage};
use crate::core::net::{Net, NetEvent};
use crate::core::runtime::{self, NetRuntimeHandle};
use crate::core::sender::Sender;
use crate::core::transport::loopback::{
    FaultyLoopbackTransport, LoopbackFabric, LoopbackTransport,
};
#[cfg(feature = "quic")]
use crate::core::transport::quic::QuicTransport;

#[cfg(feature = "tap")]
use crate::core::tap::RawTap;

/// Transport selector for `NetPlugin`.
pub enum TransportChoice {
    /// Real QUIC, listening on the given address.
    #[cfg(feature = "quic")]
    QuicListen(std::net::SocketAddr),
    /// Real QUIC client (no listen address). Use `Net::connect` to dial.
    /// Verifies server certs against Mozilla's WebPKI root store.
    #[cfg(feature = "quic")]
    QuicClient,
    /// **Insecure** QUIC client that trusts any server cert. Tests,
    /// harnesses, and dev tools only. Gated behind the
    /// `insecure-skip-verify` feature so production cdylibs cannot link
    /// it. See `QuicTransport::client_with_insecure_verifier` for the
    /// full discussion (W9 S-C1).
    #[cfg(all(feature = "quic", any(test, feature = "insecure-skip-verify")))]
    QuicClientInsecure,
    /// Loopback transport on a shared fabric. Tests / dogfood only.
    Loopback {
        fabric: LoopbackFabric,
        local: std::net::SocketAddr,
    },
    /// Pre-built QUIC transport. Caller is responsible for setup.
    #[cfg(feature = "quic")]
    BuiltQuic(Box<QuicTransport>),
    /// Pre-built loopback transport.
    BuiltLoopback(Box<LoopbackTransport>),
    /// Pre-built loopback transport with deterministic fault injection.
    BuiltFaultyLoopback(Box<FaultyLoopbackTransport>),
}

/// Type returned by `NetPlugin::send` / `bidir`. Resolves to a real
/// `Sender<T>` after `App::add_plugin(plugin)` runs (the plugin populates
/// the underlying slot at build time).
pub struct SenderHandle<T> {
    inner: Arc<Mutex<Option<Sender<T>>>>,
    kind: ChannelKind,
    _marker: PhantomData<fn(T)>,
}

impl<T> Clone for SenderHandle<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            kind: self.kind,
            _marker: PhantomData,
        }
    }
}

impl<T: NetMessage> SenderHandle<T> {
    fn new(kind: ChannelKind) -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
            kind,
            _marker: PhantomData,
        }
    }

    /// Resolve to the concrete `Sender<T>`. Panics with a clear "called
    /// before NetPlugin::build" message if the underlying plugin hasn't
    /// been added to the `App` yet.
    ///
    /// **Order:** the canonical sequence is:
    /// 1. `let plugin = NetPlugin::new()...;`
    /// 2. `let handle = plugin.send::<T>(channel);`
    /// 3. `app.add_plugin(plugin);` (runs `Plugin::build`, populates the slot)
    /// 4. `let sender = handle.get();`
    ///
    /// Use [`Self::try_get`] when you need to handle "plugin not yet built"
    /// gracefully (e.g. when wiring is conditional on user input).
    pub fn get(&self) -> Sender<T> {
        self.try_get().unwrap_or_else(|e| {
            panic!(
                "SenderHandle::get for {} called before NetPlugin::build: {}",
                std::any::type_name::<T>(),
                e
            )
        })
    }

    /// Fallible variant of [`Self::get`]: returns `Err(NetError::NotConnected)`
    /// if the underlying `NetPlugin` has not yet been added to the `App`.
    pub fn try_get(&self) -> Result<Sender<T>, NetError> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or(NetError::NotConnected)
    }

    /// The channel kind this handle was declared with.
    pub fn channel(&self) -> ChannelKind {
        self.kind
    }
}

// ---------------------------------------------------------------------------
// Plugin
// ---------------------------------------------------------------------------

type Installer = Box<dyn FnOnce(&mut App, &NetRuntimeHandle, &Net) -> Result<(), NetError> + Send>;

struct PluginState {
    transport: Option<TransportChoice>,
    declarations: Vec<Installer>,
    auth: Option<Arc<dyn AuthHandler>>,
    same_thread: bool,
}

/// Spec-aligned plugin builder.
pub struct NetPlugin {
    state: Mutex<Option<PluginState>>,
}

impl NetPlugin {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(Some(PluginState {
                transport: None,
                declarations: Vec::new(),
                auth: None,
                same_thread: false,
            })),
        }
    }

    fn with_state<F, R>(&self, f: F) -> R
    where
        F: FnOnce(&mut PluginState) -> R,
    {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let st = guard
            .as_mut()
            .expect("NetPlugin already consumed by App::add_plugin");
        f(st)
    }

    /// Use a specific transport. Default is `TransportChoice::QuicClient`.
    pub fn transport(self, choice: TransportChoice) -> Self {
        self.with_state(|st| st.transport = Some(choice));
        self
    }

    /// Run the network driver on the engine thread (pumped during the
    /// `net_drain` system). Used by tests / examples; production uses a
    /// dedicated thread.
    pub fn same_thread(self) -> Self {
        self.with_state(|st| st.same_thread = true);
        self
    }

    /// Install an auth handler (server-side only -- see `core/auth.rs`).
    pub fn auth(self, h: Arc<dyn AuthHandler>) -> Self {
        self.with_state(|st| st.auth = Some(h));
        self
    }

    /// Declare outbound for `T`. Returns a `SenderHandle<T>`; the concrete
    /// `Sender<T>` is also installed as a resource on `build`.
    pub fn send<T: NetMessage>(&self, kind: ChannelKind) -> SenderHandle<T> {
        let handle = SenderHandle::<T>::new(kind);
        let slot = handle.inner.clone();
        self.with_state(|st| {
            st.declarations.push(Box::new(move |app, runtime, net| {
                net.register(TypeId::of::<T>(), T::type_id(), kind, true, false)?;
                let sender = Sender::<T>::new(runtime.clone(), kind);
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(sender.clone());
                app.add_resource(sender);
                Ok(())
            }));
        });
        handle
    }

    /// Declare inbound for `T`. Game systems read via
    /// `Res<NetInbox<T>>::drain()`.
    pub fn recv<T: NetMessage>(&self, kind: ChannelKind) {
        self.with_state(|st| {
            st.declarations.push(Box::new(move |app, runtime, net| {
                net.register(TypeId::of::<T>(), T::type_id(), kind, false, true)?;
                let inbox: NetInbox<T> = NetInbox::new();
                runtime.attach_inbox::<T>(inbox.handle());
                app.add_resource(inbox);
                Ok(())
            }));
        });
    }

    /// Declare both directions for `T` on a single channel kind.
    pub fn bidir<T: NetMessage>(&self, kind: ChannelKind) -> SenderHandle<T> {
        let handle = SenderHandle::<T>::new(kind);
        let slot = handle.inner.clone();
        self.with_state(|st| {
            st.declarations.push(Box::new(move |app, runtime, net| {
                net.register(TypeId::of::<T>(), T::type_id(), kind, true, true)?;
                let sender = Sender::<T>::new(runtime.clone(), kind);
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(sender.clone());
                let inbox: NetInbox<T> = NetInbox::new();
                runtime.attach_inbox::<T>(inbox.handle());
                app.add_resource(sender);
                app.add_resource(inbox);
                Ok(())
            }));
        });
        handle
    }
}

impl Default for NetPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .expect("NetPlugin::build called twice");
        do_build(app, state);
    }
}

fn do_build(app: &mut App, state: PluginState) {
    // Auth handler. As of W4 the `QuicTransport` accept path consults this
    // for every incoming connection; `AuthResult::Reject` closes the
    // connection before any `NetEvent::Connected` is emitted.
    let auth = state.auth.unwrap_or_else(|| Arc::new(AcceptAll));

    let (handle, pumper) = make_runtime(state.transport, state.same_thread, auth);
    let net = Net::new(handle.clone());

    for installer in state.declarations {
        installer(app, &handle, &net).expect("network registration conflict");
    }

    app.add_event::<NetEvent>();

    #[cfg(feature = "tap")]
    {
        let tap = RawTap::new();
        handle.attach_tap(tap.handle());
        app.add_resource(tap);
    }

    app.add_resource(net);

    let pumper = Arc::new(Mutex::new(pumper));
    install_drain(app, handle.clone(), pumper.clone());
    install_flush(app, handle, pumper);
}

fn make_runtime(
    transport: Option<TransportChoice>,
    same_thread: bool,
    auth: Arc<dyn AuthHandler>,
) -> (NetRuntimeHandle, Pumper) {
    #[cfg(feature = "quic")]
    let choice = transport.unwrap_or(TransportChoice::QuicClient);
    #[cfg(not(feature = "quic"))]
    let choice = transport
        .expect("NetPlugin requires an explicit transport when the 'quic' feature is disabled");
    // `auth` is only consumed by the QUIC listen path; without `quic` the
    // loopback transports ignore it.
    #[cfg(not(feature = "quic"))]
    let _ = &auth;

    match choice {
        #[cfg(feature = "quic")]
        TransportChoice::QuicListen(addr) => {
            let t = QuicTransport::listen_with_auth(addr, auth)
                .expect("QuicTransport::listen_with_auth failed");
            if same_thread {
                let (h, p) = runtime::local(t);
                (h, Pumper::SameThread(p))
            } else {
                let (h, join) = runtime::spawn(t);
                (h, Pumper::Background(join))
            }
        }
        #[cfg(feature = "quic")]
        TransportChoice::QuicClient => {
            let t = QuicTransport::client().expect("QuicTransport::client failed");
            if same_thread {
                let (h, p) = runtime::local(t);
                (h, Pumper::SameThread(p))
            } else {
                let (h, join) = runtime::spawn(t);
                (h, Pumper::Background(join))
            }
        }
        #[cfg(all(feature = "quic", any(test, feature = "insecure-skip-verify")))]
        TransportChoice::QuicClientInsecure => {
            let t = QuicTransport::client_with_insecure_verifier()
                .expect("QuicTransport::client_with_insecure_verifier failed");
            if same_thread {
                let (h, p) = runtime::local(t);
                (h, Pumper::SameThread(p))
            } else {
                let (h, join) = runtime::spawn(t);
                (h, Pumper::Background(join))
            }
        }
        TransportChoice::Loopback { fabric, local } => {
            let t = fabric.endpoint(local);
            if same_thread {
                let (h, p) = runtime::local(t);
                (h, Pumper::SameThread(p))
            } else {
                let (h, join) = runtime::spawn(t);
                (h, Pumper::Background(join))
            }
        }
        #[cfg(feature = "quic")]
        TransportChoice::BuiltQuic(t) => {
            let t = *t;
            if same_thread {
                let (h, p) = runtime::local(t);
                (h, Pumper::SameThread(p))
            } else {
                let (h, join) = runtime::spawn(t);
                (h, Pumper::Background(join))
            }
        }
        TransportChoice::BuiltLoopback(t) => {
            let t = *t;
            if same_thread {
                let (h, p) = runtime::local(t);
                (h, Pumper::SameThread(p))
            } else {
                let (h, join) = runtime::spawn(t);
                (h, Pumper::Background(join))
            }
        }
        TransportChoice::BuiltFaultyLoopback(t) => {
            let t = *t;
            if same_thread {
                let (h, p) = runtime::local(t);
                (h, Pumper::SameThread(p))
            } else {
                let (h, join) = runtime::spawn(t);
                (h, Pumper::Background(join))
            }
        }
    }
}

enum Pumper {
    SameThread(Box<dyn FnMut() + Send>),
    /// Background-thread variant. The join handle is held only so the
    /// thread keeps living; we never join it (the OS reaps on process
    /// exit).
    #[allow(dead_code)]
    Background(std::thread::JoinHandle<()>),
}

impl Pumper {
    fn pump(&mut self) {
        if let Pumper::SameThread(p) = self {
            p();
        }
        // Background variant is driven by its own thread; nothing to do.
    }
}

// ---------------------------------------------------------------------------
// Engine-side systems
// ---------------------------------------------------------------------------

fn install_drain(app: &mut App, handle: NetRuntimeHandle, pumper: Arc<Mutex<Pumper>>) {
    // We use exclusive systems so we can: pump the runtime, then push
    // NetEvent lifecycle events into the world.
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, "net_drain", move |world| {
        pumper.lock().unwrap_or_else(|e| e.into_inner()).pump();
        let events = handle.drain_events();
        // Mirror Connected/Disconnected onto the Net resource's connection
        // list, then dispatch to NetEvent.
        if let Some(net) = world.get_resource::<Net>() {
            for ev in &events {
                match ev {
                    NetEvent::Connected { conn, .. } => net.record_connection(*conn),
                    NetEvent::Disconnected { conn, .. } => net.forget_connection(*conn),
                    NetEvent::Error { .. } => {}
                }
            }
        }
        for ev in events {
            world.send_event(ev);
        }
    });
    // Provide a marker in the same set so tests and non-exclusive systems can
    // observe/order against the named networking phase.
    app.schedule
        .add_system_to_set(Phase::EarlyUpdate, "net_drain", net_drain_marker);
}

fn install_flush(app: &mut App, _handle: NetRuntimeHandle, pumper: Arc<Mutex<Pumper>>) {
    // The flush system pumps once more so any sends issued during Update /
    // LateUpdate make it onto the wire in this tick. We register it as a
    // named system set "net_flush" inside LateUpdate per spec.
    let p_clone = pumper.clone();
    app.add_exclusive_system_to_set(Phase::LateUpdate, "net_flush", move |_world| {
        p_clone.lock().unwrap_or_else(|e| e.into_inner()).pump();
    });
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "net_flush", net_flush_marker);
}

// A pair of named-set marker systems. The actual work happens in exclusive
// systems in the same sets; markers let regular systems participate in the
// same ordering graph.
fn net_drain_marker(_: ResMut<Net>) {}
fn net_flush_marker(_: ResMut<Net>) {}
