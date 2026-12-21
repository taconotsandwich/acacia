use std::any::Any;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc as std_mpsc};
use std::thread;
use std::time::Duration;

use acacia_ecs::Resource;
use http::Method;
use tokio::sync::oneshot;

use crate::route::{ExecutionKind, RouteId, RouteTable};
use crate::{HttpServerError, HttpServerOptions};

use super::bridge::{Admission, BridgeState, IngressBudget, RunShared, StatsAtomic};
use super::transport::server_thread_main;
use super::{
    HttpResponse, HttpServerState, HttpServerStatus, HttpStartInfo, HttpStats, RequestAborted, RequestProbe,
    ServerHttpRequest, lock,
};

/// Admits every `HttpServer::start` in the process. The returned guard is held
/// until that start returns; an error refuses the start.
pub type HttpStartAdmission = fn() -> Result<Box<dyn Any>, HttpServerError>;

static START_ADMISSION: OnceLock<HttpStartAdmission> = OnceLock::new();

/// Installs the start admission once per process; later installs keep the
/// first.
pub fn install_start_admission(admission: HttpStartAdmission) {
    START_ADMISSION.get_or_init(|| admission);
}

struct ActiveServer {
    shared: Arc<RunShared>,
    shutdown: Option<oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

struct Lifecycle {
    state: HttpServerState,
    generation: u64,
    bound_addr: Option<SocketAddr>,
    active: Option<ActiveServer>,
}

impl Default for Lifecycle {
    fn default() -> Self {
        Self {
            state: HttpServerState::Stopped,
            generation: 0,
            bound_addr: None,
            active: None,
        }
    }
}

struct ServerInner {
    transition: Mutex<()>,
    lifecycle: Mutex<Lifecycle>,
    routes: Mutex<RouteTable>,
    ready: Arc<AtomicBool>,
    stats: Arc<StatsAtomic>,
    fatal_error: Mutex<Option<String>>,
}

#[derive(Clone)]
pub struct HttpServer {
    inner: Arc<ServerInner>,
}

impl Resource for HttpServer {}

impl HttpServer {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(ServerInner {
                transition: Mutex::new(()),
                lifecycle: Mutex::new(Lifecycle::default()),
                routes: Mutex::new(RouteTable::default()),
                ready: Arc::new(AtomicBool::new(false)),
                stats: Arc::new(StatsAtomic::default()),
                fatal_error: Mutex::new(None),
            }),
        }
    }

    pub fn register_route(
        &self,
        method: Method,
        template: impl Into<String>,
        execution: ExecutionKind,
    ) -> Result<RouteId, HttpServerError> {
        let lifecycle = lock(&self.inner.lifecycle);
        if lifecycle.state != HttpServerState::Stopped {
            return Err(HttpServerError::AlreadyRunning);
        }
        let result = lock(&self.inner.routes).register(method, template.into(), execution);
        drop(lifecycle);
        result
    }

    pub fn clear_routes(&self) -> Result<(), HttpServerError> {
        let lifecycle = lock(&self.inner.lifecycle);
        if lifecycle.state != HttpServerState::Stopped {
            return Err(HttpServerError::AlreadyRunning);
        }
        *lock(&self.inner.routes) = RouteTable::default();
        Ok(())
    }

    pub fn start(&self, config: HttpServerOptions) -> Result<HttpStartInfo, HttpServerError> {
        config.validate()?;
        let _admission = START_ADMISSION.get().map(|admit| admit()).transpose()?;
        let _transition = lock(&self.inner.transition);
        let mut lifecycle = lock(&self.inner.lifecycle);
        if lifecycle.state != HttpServerState::Stopped {
            return Err(HttpServerError::AlreadyRunning);
        }

        let std_listener = StdTcpListener::bind(config.bind_addr).map_err(HttpServerError::Bind)?;
        std_listener.set_nonblocking(true).map_err(HttpServerError::Bind)?;
        let bound_addr = std_listener.local_addr().map_err(HttpServerError::Bind)?;
        let generation = lifecycle
            .generation
            .checked_add(1)
            .ok_or_else(|| HttpServerError::Runtime("server generation space exhausted".to_owned()))?;
        let shared = Arc::new(RunShared {
            generation,
            routes: lock(&self.inner.routes).clone(),
            limits: config.limits.clone(),
            accepting: AtomicBool::new(true),
            ready: self.inner.ready.clone(),
            stats: self.inner.stats.clone(),
            admission: Mutex::new(Admission {
                active: 0,
                pending: 0,
                pending_bytes: 0,
            }),
            ingress: IngressBudget::new(config.limits.max_pending_bytes),
            bridge: Mutex::new(BridgeState::default()),
            next_request_id: AtomicU64::new(1),
        });
        self.inner.ready.store(false, Ordering::Release);
        self.inner.stats.reset(generation);

        let (shutdown_sender, shutdown_receiver) = oneshot::channel();
        let (startup_sender, startup_receiver) = std_mpsc::sync_channel(1);
        let thread_shared = shared.clone();
        let shutdown_grace = config.shutdown_grace;
        let server_thread = thread::Builder::new()
            .name(format!("acacia-http-server-{generation}"))
            .spawn(move || {
                server_thread_main(
                    std_listener,
                    thread_shared,
                    shutdown_receiver,
                    shutdown_grace,
                    startup_sender,
                );
            })
            .map_err(|error| HttpServerError::Runtime(error.to_string()))?;

        match startup_receiver.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => {}
            Ok(Err(message)) => {
                let _ = server_thread.join();
                return Err(HttpServerError::Runtime(message));
            }
            Err(error) => {
                let _ = shutdown_sender.send(());
                let _ = server_thread.join();
                return Err(HttpServerError::Runtime(format!(
                    "HTTP runtime startup did not complete: {error}"
                )));
            }
        }

        lifecycle.state = HttpServerState::Running;
        lifecycle.generation = generation;
        lifecycle.bound_addr = Some(bound_addr);
        lifecycle.active = Some(ActiveServer {
            shared,
            shutdown: Some(shutdown_sender),
            thread: Some(server_thread),
        });
        *lock(&self.inner.fatal_error) = None;
        Ok(HttpStartInfo { generation, bound_addr })
    }

    pub fn begin_stop(&self) -> Result<(), HttpServerError> {
        let shutdown = {
            let mut lifecycle = lock(&self.inner.lifecycle);
            match lifecycle.state {
                HttpServerState::Stopped => return Err(HttpServerError::NotRunning),
                HttpServerState::Stopping => return Ok(()),
                HttpServerState::Running => lifecycle.state = HttpServerState::Stopping,
            }
            let active = lifecycle.active.as_mut().ok_or(HttpServerError::NotRunning)?;
            active.shared.accepting.store(false, Ordering::Release);
            self.inner.ready.store(false, Ordering::Release);
            active.shutdown.take()
        };
        if let Some(shutdown) = shutdown {
            let _ = shutdown.send(());
        }
        Ok(())
    }

    pub fn stop(&self) -> Result<(), HttpServerError> {
        let _transition = lock(&self.inner.transition);
        if lock(&self.inner.lifecycle).state == HttpServerState::Stopped {
            return Ok(());
        }
        self.begin_stop()?;
        let server_thread = {
            let mut lifecycle = lock(&self.inner.lifecycle);
            lifecycle
                .active
                .as_mut()
                .ok_or(HttpServerError::NotRunning)?
                .thread
                .take()
        };
        let join_result = server_thread.map(thread::JoinHandle::join);

        self.inner.stats.clear_instantaneous();

        let mut lifecycle = lock(&self.inner.lifecycle);
        lifecycle.active = None;
        lifecycle.state = HttpServerState::Stopped;
        lifecycle.bound_addr = None;
        self.inner.ready.store(false, Ordering::Release);
        match join_result {
            Some(Err(_)) => Err(HttpServerError::Runtime("HTTP runtime thread panicked".to_owned())),
            _ => Ok(()),
        }
    }

    pub fn set_ready(&self, ready: bool) -> Result<(), HttpServerError> {
        let lifecycle = lock(&self.inner.lifecycle);
        if lifecycle.state != HttpServerState::Running {
            return Err(HttpServerError::NotRunning);
        }
        self.inner.ready.store(ready, Ordering::Release);
        drop(lifecycle);
        Ok(())
    }

    pub fn status(&self) -> HttpServerStatus {
        let lifecycle = lock(&self.inner.lifecycle);
        HttpServerStatus {
            state: lifecycle.state,
            generation: lifecycle.generation,
            bound_addr: lifecycle.bound_addr,
            ready: lifecycle.state == HttpServerState::Running && self.inner.ready.load(Ordering::Acquire),
        }
    }

    pub fn stats(&self) -> HttpStats {
        self.inner.stats.snapshot()
    }

    pub fn report_fatal_error(&self, message: impl Into<String>) {
        *lock(&self.inner.fatal_error) = Some(message.into());
    }

    pub fn fatal_error(&self) -> Option<String> {
        lock(&self.inner.fatal_error).clone()
    }

    pub fn try_next_request(&self) -> Result<Option<ServerHttpRequest>, HttpServerError> {
        let shared = self.active_shared()?;
        shared.try_next()
    }

    pub(crate) fn request_probe(&self) -> Result<Option<RequestProbe>, HttpServerError> {
        let shared = self.active_shared()?;
        Ok(shared.probe())
    }

    pub(crate) fn copy_next_request(
        &self,
        generation: u64,
        request_id: u64,
        output: &mut [u8],
    ) -> Result<usize, HttpServerError> {
        let shared = self.active_shared()?;
        if shared.generation != generation {
            return Err(HttpServerError::RequestChanged);
        }
        shared.copy_next(generation, request_id, output)
    }

    pub(crate) fn drain_aborted_requests(&self, output: &mut [RequestAborted]) -> Result<usize, HttpServerError> {
        let shared = self.active_shared()?;
        Ok(shared.drain_aborted(output))
    }

    pub fn complete(&self, generation: u64, request_id: u64, response: HttpResponse) -> Result<(), HttpServerError> {
        let shared = self.active_shared().map_err(|_| HttpServerError::StaleCompletion)?;
        if shared.generation != generation {
            return Err(HttpServerError::StaleCompletion);
        }
        shared.complete(request_id, response)
    }

    #[cfg(feature = "script-bridge")]
    pub(crate) fn completion_wire_limits(
        &self,
        generation: u64,
        request_id: u64,
    ) -> Result<(usize, usize, usize), HttpServerError> {
        let shared = self.active_shared().map_err(|_| HttpServerError::StaleCompletion)?;
        if shared.generation != generation {
            return Err(HttpServerError::StaleCompletion);
        }
        if !shared.has_claimed_responder(request_id) {
            return Err(HttpServerError::StaleCompletion);
        }
        let header_frame_bytes =
            12usize
                .checked_add(
                    shared.limits.max_response_headers.checked_mul(8).ok_or_else(|| {
                        HttpServerError::InvalidConfig("response header frame limit overflow".to_owned())
                    })?,
                )
                .and_then(|value| value.checked_add(shared.limits.max_response_header_bytes))
                .ok_or_else(|| HttpServerError::InvalidConfig("response header frame limit overflow".to_owned()))?;
        Ok((
            header_frame_bytes,
            shared.limits.max_response_headers,
            shared.limits.max_response_body_bytes,
        ))
    }

    fn active_shared(&self) -> Result<Arc<RunShared>, HttpServerError> {
        lock(&self.inner.lifecycle)
            .active
            .as_ref()
            .map(|active| active.shared.clone())
            .ok_or(HttpServerError::NotRunning)
    }
}

impl Default for HttpServer {
    fn default() -> Self {
        Self::new()
    }
}
