//! The `NetPlugin` builder and `build(&mut App)` entry point.
//!
//! Per-direction declarations at plugin construction. Outbound returns a
//! typed `Sender<T>`; inbound becomes a per-`T` `NetInbox<T>` resource.
//!
//! On `build`:
//!   - install a stopped, world-owned `NetSession`
//!   - retain endpoint configuration without opening a socket
//!   - spawn the idle network driver (or install the same-thread pumper)
//!   - register each declared `Sender<T>` as a resource
//!   - register each declared `NetInbox<T>` as a resource (replaces
//!     `add_event::<NetIncoming<T>>` per IMPLEMENTATION NOTE in
//!     `core/message.rs`)
//!   - if `feature = "tap"`: register `RawTap` as a resource
//!   - register `NetEvent` with `app.add_event::<NetEvent>()`
//!   - install the systems:
//!       * `EarlyUpdate` -> `"net_drain"`: give a session that started its link
//!         conditions, drain inbound into inbox queues and emit `NetEvent`
//!         lifecycle events.
//!       * `EarlyUpdate` -> `"net_publish_bound"`, after `"net_drain"`: publish
//!         the endpoints a session bound as launch values.
//!       * `LateUpdate`  -> `"net_flush"`: give a session that started its link
//!         conditions, and tick the runtime to push any engine-thread-enqueued
//!         sends onto the wire.

use std::any::TypeId;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

use acacia_app::{App, Plugin};
use acacia_ecs::{Phase, ResMut};

use crate::core::auth::AuthHandler;
use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
#[cfg(any(feature = "quic", feature = "websocket"))]
use crate::core::launch;
use crate::core::link;
use crate::core::message::{NetInbox, NetMessage};
use crate::core::net::{NetEvent, NetSession, publish_net_event_to_queue};
use crate::core::runtime::{self, NetRuntimeHandle};
use crate::core::sender::Sender;
use crate::core::transport::EndpointFactory;
pub use crate::core::transport::TransportChoice;

#[cfg(feature = "tap")]
use crate::core::tap::RawTap;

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

type Installer = Box<dyn FnOnce(&mut App, &NetRuntimeHandle, &NetSession) -> Result<(), NetError> + Send>;

struct PluginState {
    transport: Option<TransportChoice>,
    declarations: Vec<Installer>,
    auth: Option<Arc<dyn AuthHandler>>,
    same_thread: bool,
}

/// Plugin builder.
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
        let st = guard.as_mut().expect("NetPlugin already consumed by App::add_plugin");
        f(st)
    }

    /// Configure the endpoint factory. Unconfigured sessions fail closed.
    /// Endpoint construction is deferred until the session starts.
    pub fn transport(self, choice: impl Into<TransportChoice>) -> Self {
        let choice = choice.into();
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
    assert!(
        app.world.get_resource::<NetSession>().is_none(),
        "NetPlugin can install only one NetSession per World"
    );
    let factory = EndpointFactory::new(state.transport, state.auth);
    let (handle, owner) = runtime::create(factory, state.same_thread);
    acacia_inspection::register_provider(
        &mut app.world,
        acacia_inspection::InspectionProviderFactory(crate::inspection::net_inspection_provider),
    );
    let net = NetSession::new(handle.clone(), owner.clone());

    for installer in state.declarations {
        installer(app, &handle, &net).expect("network registration conflict");
    }

    app.add_event::<NetEvent>();

    #[cfg(feature = "replication")]
    if app
        .world
        .get_resource::<crate::replication::ReplicationBridgeSession>()
        .is_none()
    {
        app.add_resource(crate::replication::ReplicationBridgeSession::new());
    }

    #[cfg(feature = "tap")]
    {
        let tap = RawTap::new();
        handle.attach_tap(tap.handle());
        app.add_resource(tap);
    }

    app.add_resource(net);
    #[cfg(feature = "script-replication")]
    crate::replication::native_transport::attach(&mut app.world);
    let shutdown_owner = owner.clone();
    app.add_shutdown_hook("network-runtime", move |_world| {
        shutdown_owner.shutdown().map_err(Into::into)
    });

    app.add_resource(link::ConditionedGeneration::default());
    install_drain(app, handle.clone(), owner.clone());
    #[cfg(any(feature = "quic", feature = "websocket"))]
    install_bound_publish(app);
    install_flush(app, handle, owner);
}

// ---------------------------------------------------------------------------
// Engine-side systems
// ---------------------------------------------------------------------------

fn install_drain(app: &mut App, handle: NetRuntimeHandle, owner: Arc<runtime::RuntimeOwner>) {
    // We use exclusive systems so we can: pump the runtime, then push
    // NetEvent lifecycle events into the world.
    app.add_exclusive_system_to_set(Phase::EarlyUpdate, "net_drain", move |world| {
        link::apply_launch_conditions(world);
        owner.pump();
        let events = handle.drain_events();
        if !events.is_empty() {
            let mut queue = world.remove_resource::<acacia_events::EngineEventQueue>();
            if let Some(net) = world.get_resource::<NetSession>() {
                dispatch_events_to_session_and_queue(Some(&net), &events, queue.as_mut());
            } else {
                dispatch_events_to_session_and_queue(None, &events, queue.as_mut());
            }
            if let Some(queue) = queue {
                world.insert_resource(queue);
            }
            for ev in events {
                world.send_event(ev);
            }
        }
    });
    // Provide a marker in the same set so tests and non-exclusive systems can
    // observe/order against the named networking phase.
    app.schedule
        .add_system_to_set(Phase::EarlyUpdate, "net_drain", net_drain_marker);
}

/// Publishes in the phase that pumps the driver and after it, so an endpoint
/// that this frame's `net_drain` opened is published in the same frame.
#[cfg(any(feature = "quic", feature = "websocket"))]
fn install_bound_publish(app: &mut App) {
    app.add_resource(launch::PublishedGeneration::default());
    app.schedule
        .add_system_to_set(Phase::EarlyUpdate, "net_publish_bound", launch::publish_bound_endpoints);
    app.schedule
        .configure_set_order(Phase::EarlyUpdate, "net_drain", "net_publish_bound");
}

fn install_flush(app: &mut App, _handle: NetRuntimeHandle, owner: Arc<runtime::RuntimeOwner>) {
    // The flush system pumps once more so any sends issued during Update /
    // LateUpdate make it onto the wire in this tick. We register it as a
    // named system set "net_flush" inside LateUpdate.
    app.add_exclusive_system_to_set(Phase::LateUpdate, "net_flush", move |world| {
        link::apply_launch_conditions(world);
        owner.pump();
    });
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "net_flush", net_flush_marker);
}

// A pair of named-set marker systems. The actual work happens in exclusive
// systems in the same sets; markers let regular systems participate in the
// same ordering graph.
fn net_drain_marker(_: ResMut<NetSession>) {}
fn net_flush_marker(_: ResMut<NetSession>) {}

pub(crate) fn dispatch_events_to_session_and_queue(
    net: Option<&NetSession>,
    events: &[NetEvent],
    mut queue: Option<&mut acacia_events::EngineEventQueue>,
) {
    for ev in events {
        if let Some(net) = net {
            match ev {
                NetEvent::Connected { conn, .. } => net.record_connection(*conn),
                NetEvent::Disconnected { conn, .. } => net.forget_connection(*conn),
                NetEvent::Error { conn: Some(conn), .. } => net.clear_pending_dial_for(*conn),
                NetEvent::Error { conn: None, .. } => {}
            }
        }
        if let Some(q) = queue.as_deref_mut() {
            publish_net_event_to_queue(q, ev);
        }
    }
}
