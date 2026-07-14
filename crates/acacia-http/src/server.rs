use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc as std_mpsc, Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use acacia_app::{App, Plugin};
use acacia_ecs::Resource;
#[cfg(feature = "ffi")]
use acacia_ecs::{Phase, World};
use bytes::{Bytes, BytesMut};
use http::header::{ALLOW, CONTENT_LENGTH, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder as ConnectionBuilder;
use hyper_util::server::graceful::GracefulShutdown;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::route::{
    CanonicalPath, ExecutionKind, OperationalRoute, Resolution, RouteId, RouteParam, RouteTable,
};
use crate::{HttpError, HttpLimits, HttpServerConfig};

type ResponseBody = Full<Bytes>;
type HttpResult = Response<ResponseBody>;

#[cfg(feature = "ffi")]
pub type HttpPumpCallback = unsafe extern "C-unwind" fn() -> u32;

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub generation: u64,
    pub request_id: u64,
    pub route_id: RouteId,
    pub execution: ExecutionKind,
    pub method: Method,
    pub target: String,
    pub remote_addr: SocketAddr,
    pub headers: HeaderMap,
    pub params: Vec<RouteParam>,
    pub body: Bytes,
    deadline: Instant,
}

impl HttpRequest {
    pub fn path(&self) -> &str {
        self.target
            .split_once('?')
            .map_or(&self.target, |(path, _)| path)
    }

    pub fn remaining_time(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl HttpResponse {
    pub fn new(status: StatusCode, body: impl Into<Bytes>) -> Self {
        Self {
            status,
            headers: HeaderMap::new(),
            body: body.into(),
        }
    }

    pub fn json(status: StatusCode, body: impl Into<Bytes>) -> Self {
        let mut response = Self::new(status, body);
        response.headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        response
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpServerState {
    Stopped,
    Running,
    Stopping,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpStartInfo {
    pub generation: u64,
    pub bound_addr: SocketAddr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpServerStatus {
    pub state: HttpServerState,
    pub generation: u64,
    pub bound_addr: Option<SocketAddr>,
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HttpStats {
    pub generation: u64,
    pub accepted_connections: u64,
    pub active_connections: u64,
    pub rejected_connections: u64,
    pub received_requests: u64,
    pub accepted_requests: u64,
    pub completed_requests: u64,
    pub rejected_requests: u64,
    pub timed_out_requests: u64,
    pub aborted_requests: u64,
    pub request_bytes: u64,
    pub response_bytes: u64,
    pub active_requests: u64,
    pub pending_requests: u64,
    pub pending_bytes: u64,
    pub queued_requests: u64,
    pub peak_pending_requests: u64,
    pub peak_pending_bytes: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestProbe {
    pub generation: u64,
    pub request_id: u64,
    pub required_bytes: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RequestAborted {
    pub generation: u64,
    pub request_id: u64,
}

#[derive(Default)]
struct StatsAtomic {
    generation: AtomicU64,
    accepted_connections: AtomicU64,
    active_connections: AtomicU64,
    rejected_connections: AtomicU64,
    received_requests: AtomicU64,
    accepted_requests: AtomicU64,
    completed_requests: AtomicU64,
    rejected_requests: AtomicU64,
    timed_out_requests: AtomicU64,
    aborted_requests: AtomicU64,
    request_bytes: AtomicU64,
    response_bytes: AtomicU64,
    active_requests: AtomicU64,
    pending_requests: AtomicU64,
    pending_bytes: AtomicU64,
    queued_requests: AtomicU64,
    peak_pending_requests: AtomicU64,
    peak_pending_bytes: AtomicU64,
}

impl StatsAtomic {
    fn reset(&self, generation: u64) {
        self.generation.store(generation, Ordering::Release);
        for counter in [
            &self.accepted_connections,
            &self.active_connections,
            &self.rejected_connections,
            &self.received_requests,
            &self.accepted_requests,
            &self.completed_requests,
            &self.rejected_requests,
            &self.timed_out_requests,
            &self.aborted_requests,
            &self.request_bytes,
            &self.response_bytes,
            &self.active_requests,
            &self.pending_requests,
            &self.pending_bytes,
            &self.queued_requests,
            &self.peak_pending_requests,
            &self.peak_pending_bytes,
        ] {
            counter.store(0, Ordering::Release);
        }
    }

    fn snapshot(&self) -> HttpStats {
        HttpStats {
            generation: self.generation.load(Ordering::Acquire),
            accepted_connections: self.accepted_connections.load(Ordering::Relaxed),
            active_connections: self.active_connections.load(Ordering::Relaxed),
            rejected_connections: self.rejected_connections.load(Ordering::Relaxed),
            received_requests: self.received_requests.load(Ordering::Relaxed),
            accepted_requests: self.accepted_requests.load(Ordering::Relaxed),
            completed_requests: self.completed_requests.load(Ordering::Relaxed),
            rejected_requests: self.rejected_requests.load(Ordering::Relaxed),
            timed_out_requests: self.timed_out_requests.load(Ordering::Relaxed),
            aborted_requests: self.aborted_requests.load(Ordering::Relaxed),
            request_bytes: self.request_bytes.load(Ordering::Relaxed),
            response_bytes: self.response_bytes.load(Ordering::Relaxed),
            active_requests: self.active_requests.load(Ordering::Relaxed),
            pending_requests: self.pending_requests.load(Ordering::Relaxed),
            pending_bytes: self.pending_bytes.load(Ordering::Relaxed),
            queued_requests: self.queued_requests.load(Ordering::Relaxed),
            peak_pending_requests: self.peak_pending_requests.load(Ordering::Relaxed),
            peak_pending_bytes: self.peak_pending_bytes.load(Ordering::Relaxed),
        }
    }

    fn clear_instantaneous(&self) {
        for gauge in [
            &self.active_connections,
            &self.active_requests,
            &self.pending_requests,
            &self.pending_bytes,
            &self.queued_requests,
        ] {
            gauge.store(0, Ordering::Release);
        }
    }
}

struct Admission {
    active: usize,
    pending: usize,
    pending_bytes: usize,
}

struct IngressBudget {
    capacity: usize,
    reserved: Mutex<usize>,
}

impl IngressBudget {
    fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            capacity,
            reserved: Mutex::new(0),
        })
    }

    fn reservation(self: &Arc<Self>) -> IngressReservation {
        IngressReservation {
            budget: self.clone(),
            bytes: 0,
        }
    }

    #[cfg(test)]
    fn reserved_bytes(&self) -> usize {
        *lock(&self.reserved)
    }
}

struct IngressReservation {
    budget: Arc<IngressBudget>,
    bytes: usize,
}

impl IngressReservation {
    fn try_grow(&mut self, additional: usize) -> bool {
        let Some(next_reservation) = self.bytes.checked_add(additional) else {
            return false;
        };
        let mut reserved = lock(&self.budget.reserved);
        let Some(next_total) = reserved.checked_add(additional) else {
            return false;
        };
        if next_total > self.budget.capacity {
            return false;
        }
        *reserved = next_total;
        self.bytes = next_reservation;
        true
    }

    fn shrink_to(&mut self, bytes: usize) {
        assert!(
            bytes <= self.bytes,
            "ingress reservation cannot grow via shrink"
        );
        let released = self.bytes - bytes;
        let mut reserved = lock(&self.budget.reserved);
        *reserved = reserved
            .checked_sub(released)
            .expect("ingress reservation accounting underflow");
        self.bytes = bytes;
    }

    fn bytes(&self) -> usize {
        self.bytes
    }
}

impl Drop for IngressReservation {
    fn drop(&mut self) {
        let mut reserved = lock(&self.budget.reserved);
        *reserved = reserved
            .checked_sub(self.bytes)
            .expect("ingress reservation accounting underflow");
    }
}

struct PendingRequest {
    request: HttpRequest,
    cost: usize,
}

struct ResponderEntry {
    sender: oneshot::Sender<HttpResponse>,
    claimed: bool,
}

#[derive(Default)]
struct BridgeState {
    queue: VecDeque<PendingRequest>,
    responders: HashMap<u64, ResponderEntry>,
    aborted: VecDeque<RequestAborted>,
    abort_reservations: usize,
}

struct HttpRequestDraft {
    route_id: RouteId,
    execution: ExecutionKind,
    method: Method,
    target: String,
    remote_addr: SocketAddr,
    headers: HeaderMap,
    params: Vec<RouteParam>,
    body: Bytes,
    deadline: Instant,
}

struct RunShared {
    generation: u64,
    routes: RouteTable,
    limits: HttpLimits,
    accepting: AtomicBool,
    ready: Arc<AtomicBool>,
    stats: Arc<StatsAtomic>,
    admission: Mutex<Admission>,
    ingress: Arc<IngressBudget>,
    bridge: Mutex<BridgeState>,
    next_request_id: AtomicU64,
}

impl RunShared {
    fn begin_request(&self) -> bool {
        let mut admission = lock(&self.admission);
        if admission.active >= self.limits.max_concurrent_requests {
            self.stats.rejected_requests.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        admission.active += 1;
        self.stats.active_requests.fetch_add(1, Ordering::Relaxed);
        true
    }

    fn end_request(&self) {
        let mut admission = lock(&self.admission);
        admission.active = admission.active.saturating_sub(1);
        self.stats.active_requests.fetch_sub(1, Ordering::Relaxed);
    }

    fn enqueue(
        &self,
        draft: HttpRequestDraft,
        cost: usize,
    ) -> Result<(u64, oneshot::Receiver<HttpResponse>), HttpError> {
        let mut admission = lock(&self.admission);
        if admission.pending >= self.limits.max_pending_requests {
            return Err(HttpError::Backpressure);
        }

        let request_id = self.next_request_id.fetch_add(1, Ordering::Relaxed);
        if request_id == u64::MAX {
            return Err(HttpError::Runtime(
                "request identifier space exhausted".to_owned(),
            ));
        }
        let request = HttpRequest {
            generation: self.generation,
            request_id,
            route_id: draft.route_id,
            execution: draft.execution,
            method: draft.method,
            target: draft.target,
            remote_addr: draft.remote_addr,
            headers: draft.headers,
            params: draft.params,
            body: draft.body,
            deadline: draft.deadline,
        };
        let (sender, receiver) = oneshot::channel();
        let mut bridge = lock(&self.bridge);
        bridge.responders.insert(
            request_id,
            ResponderEntry {
                sender,
                claimed: false,
            },
        );
        bridge.queue.push_back(PendingRequest { request, cost });

        admission.pending += 1;
        admission.pending_bytes += cost;
        let pending = admission.pending as u64;
        let pending_bytes = admission.pending_bytes as u64;
        drop(admission);

        self.stats.accepted_requests.fetch_add(1, Ordering::Relaxed);
        self.stats
            .request_bytes
            .fetch_add(cost as u64, Ordering::Relaxed);
        self.stats
            .pending_requests
            .store(pending, Ordering::Relaxed);
        self.stats
            .pending_bytes
            .store(pending_bytes, Ordering::Relaxed);
        self.stats.queued_requests.fetch_add(1, Ordering::Relaxed);
        update_peak(&self.stats.peak_pending_requests, pending);
        update_peak(&self.stats.peak_pending_bytes, pending_bytes);
        Ok((request_id, receiver))
    }

    fn finish_pending(&self, cost: usize) {
        let mut admission = lock(&self.admission);
        admission.pending = admission.pending.saturating_sub(1);
        admission.pending_bytes = admission.pending_bytes.saturating_sub(cost);
        self.stats
            .pending_requests
            .store(admission.pending as u64, Ordering::Relaxed);
        self.stats
            .pending_bytes
            .store(admission.pending_bytes as u64, Ordering::Relaxed);
    }

    fn remove_queued(bridge: &mut BridgeState, request_id: u64) -> Option<usize> {
        let index = bridge
            .queue
            .iter()
            .position(|pending| pending.request.request_id == request_id)?;
        let pending = bridge.queue.remove(index)?;
        Some(pending.cost)
    }

    fn cancel(&self, request_id: u64) {
        let mut bridge = lock(&self.bridge);
        let responder = bridge.responders.remove(&request_id);
        if Self::remove_queued(&mut bridge, request_id).is_some() {
            self.stats.queued_requests.fetch_sub(1, Ordering::Relaxed);
        }
        let Some(responder) = responder else {
            return;
        };
        if responder.claimed {
            self.queue_claimed_abort(&mut bridge, request_id);
        }
        self.stats.aborted_requests.fetch_add(1, Ordering::Relaxed);
    }

    fn abort_all(&self) {
        let mut bridge = lock(&self.bridge);
        let queued = bridge.queue.len() as u64;
        bridge.queue.clear();
        self.stats
            .queued_requests
            .fetch_sub(queued, Ordering::Relaxed);

        let responders = std::mem::take(&mut bridge.responders);
        let aborted = responders.len() as u64;
        for (request_id, responder) in responders {
            if responder.claimed {
                self.queue_claimed_abort(&mut bridge, request_id);
            }
            let _ = responder.sender.send(service_unavailable_response());
        }
        self.stats
            .aborted_requests
            .fetch_add(aborted, Ordering::Relaxed);
    }

    fn complete(&self, request_id: u64, response: HttpResponse) -> Result<(), HttpError> {
        validate_response(&self.limits, &response)?;
        let mut bridge = lock(&self.bridge);
        let Some(responder) = bridge.responders.get(&request_id) else {
            return Err(HttpError::StaleCompletion);
        };
        if !responder.claimed {
            return Err(HttpError::StaleCompletion);
        }
        let responder = bridge
            .responders
            .remove(&request_id)
            .expect("checked responder must remain present");
        if responder.sender.send(response).is_err() {
            self.queue_claimed_abort(&mut bridge, request_id);
            self.stats.aborted_requests.fetch_add(1, Ordering::Relaxed);
            return Err(HttpError::StaleCompletion);
        }
        bridge.abort_reservations = bridge
            .abort_reservations
            .checked_sub(1)
            .expect("claimed request must own an abort reservation");
        Ok(())
    }

    fn try_next(&self) -> Result<Option<HttpRequest>, HttpError> {
        let mut bridge = lock(&self.bridge);
        let Some(request_id) = bridge
            .queue
            .front()
            .map(|pending| pending.request.request_id)
        else {
            return Ok(None);
        };
        self.claim(&mut bridge, request_id)?;
        let pending = bridge
            .queue
            .pop_front()
            .expect("claimed queue head must remain present");
        self.stats.queued_requests.fetch_sub(1, Ordering::Relaxed);
        Ok(Some(pending.request))
    }

    fn probe(&self) -> Option<RequestProbe> {
        let bridge = lock(&self.bridge);
        let request = &bridge.queue.front()?.request;
        Some(RequestProbe {
            generation: request.generation,
            request_id: request.request_id,
            required_bytes: crate::wire::encoded_request_len(request),
        })
    }

    fn copy_next(
        &self,
        generation: u64,
        request_id: u64,
        output: &mut [u8],
    ) -> Result<usize, HttpError> {
        let mut bridge = lock(&self.bridge);
        let Some(pending) = bridge.queue.front() else {
            return Err(HttpError::NoRequest);
        };
        if pending.request.generation != generation || pending.request.request_id != request_id {
            return Err(HttpError::RequestChanged);
        }
        let required = crate::wire::encoded_request_len(&pending.request);
        if output.len() < required {
            return Err(HttpError::BufferTooSmall { required });
        }
        self.claim(&mut bridge, request_id)?;
        let pending = bridge
            .queue
            .front()
            .expect("claimed queue head must remain present");
        let written = crate::wire::encode_request(&pending.request, output);
        bridge.queue.pop_front();
        self.stats.queued_requests.fetch_sub(1, Ordering::Relaxed);
        Ok(written)
    }

    fn claim(&self, bridge: &mut BridgeState, request_id: u64) -> Result<(), HttpError> {
        if bridge
            .aborted
            .len()
            .checked_add(bridge.abort_reservations)
            .is_none_or(|used| used >= self.limits.max_pending_requests)
        {
            return Err(HttpError::Backpressure);
        }
        let responder = bridge
            .responders
            .get_mut(&request_id)
            .expect("queued request must have a responder");
        assert!(
            !responder.claimed,
            "queued request cannot already be claimed"
        );
        responder.claimed = true;
        bridge.abort_reservations += 1;
        Ok(())
    }

    fn queue_claimed_abort(&self, bridge: &mut BridgeState, request_id: u64) {
        bridge.abort_reservations = bridge
            .abort_reservations
            .checked_sub(1)
            .expect("claimed request must own an abort reservation");
        assert!(
            bridge.aborted.len() < self.limits.max_pending_requests,
            "claimed abort reservation must guarantee queue capacity"
        );
        bridge.aborted.push_back(RequestAborted {
            generation: self.generation,
            request_id,
        });
    }

    fn drain_aborted(&self, output: &mut [RequestAborted]) -> usize {
        let mut bridge = lock(&self.bridge);
        let count = output.len().min(bridge.aborted.len());
        for slot in &mut output[..count] {
            *slot = bridge
                .aborted
                .pop_front()
                .expect("drain count is bounded by queue length");
        }
        count
    }
}

struct ActiveConnectionGuard {
    stats: Arc<StatsAtomic>,
}

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        self.stats
            .active_connections
            .fetch_sub(1, Ordering::Relaxed);
    }
}

struct ActiveRequestGuard {
    shared: Arc<RunShared>,
}

impl Drop for ActiveRequestGuard {
    fn drop(&mut self) {
        self.shared.end_request();
    }
}

struct PendingRequestGuard {
    shared: Arc<RunShared>,
    request_id: u64,
    cost: usize,
    _ingress: IngressReservation,
}

impl Drop for PendingRequestGuard {
    fn drop(&mut self) {
        self.shared.cancel(self.request_id);
        self.shared.finish_pending(self.cost);
    }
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
    #[cfg(feature = "ffi")]
    pump_callback: Mutex<Option<HttpPumpCallback>>,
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
                #[cfg(feature = "ffi")]
                pump_callback: Mutex::new(None),
            }),
        }
    }

    pub fn register_route(
        &self,
        method: Method,
        template: impl Into<String>,
        execution: ExecutionKind,
    ) -> Result<RouteId, HttpError> {
        let lifecycle = lock(&self.inner.lifecycle);
        if lifecycle.state != HttpServerState::Stopped {
            return Err(HttpError::AlreadyRunning);
        }
        let result = lock(&self.inner.routes).register(method, template.into(), execution);
        drop(lifecycle);
        result
    }

    pub fn clear_routes(&self) -> Result<(), HttpError> {
        let lifecycle = lock(&self.inner.lifecycle);
        if lifecycle.state != HttpServerState::Stopped {
            return Err(HttpError::AlreadyRunning);
        }
        *lock(&self.inner.routes) = RouteTable::default();
        Ok(())
    }

    pub fn start(&self, config: HttpServerConfig) -> Result<HttpStartInfo, HttpError> {
        config.validate()?;
        #[cfg(feature = "ffi")]
        let _managed_play_admission =
            acacia_scripting_core::dispatch::enter_managed_play_service_start()
                .map_err(HttpError::Runtime)?;
        let _transition = lock(&self.inner.transition);
        let mut lifecycle = lock(&self.inner.lifecycle);
        if lifecycle.state != HttpServerState::Stopped {
            return Err(HttpError::AlreadyRunning);
        }

        let std_listener = StdTcpListener::bind(config.bind_addr).map_err(HttpError::Bind)?;
        std_listener
            .set_nonblocking(true)
            .map_err(HttpError::Bind)?;
        let bound_addr = std_listener.local_addr().map_err(HttpError::Bind)?;
        let generation = lifecycle
            .generation
            .checked_add(1)
            .ok_or_else(|| HttpError::Runtime("server generation space exhausted".to_owned()))?;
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
            .name(format!("acacia-http-{generation}"))
            .spawn(move || {
                server_thread_main(
                    std_listener,
                    thread_shared,
                    shutdown_receiver,
                    shutdown_grace,
                    startup_sender,
                );
            })
            .map_err(|error| HttpError::Runtime(error.to_string()))?;

        match startup_receiver.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => {}
            Ok(Err(message)) => {
                let _ = server_thread.join();
                return Err(HttpError::Runtime(message));
            }
            Err(error) => {
                let _ = shutdown_sender.send(());
                let _ = server_thread.join();
                return Err(HttpError::Runtime(format!(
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
        Ok(HttpStartInfo {
            generation,
            bound_addr,
        })
    }

    pub fn begin_stop(&self) -> Result<(), HttpError> {
        let shutdown = {
            let mut lifecycle = lock(&self.inner.lifecycle);
            match lifecycle.state {
                HttpServerState::Stopped => return Err(HttpError::NotRunning),
                HttpServerState::Stopping => return Ok(()),
                HttpServerState::Running => lifecycle.state = HttpServerState::Stopping,
            }
            let active = lifecycle.active.as_mut().ok_or(HttpError::NotRunning)?;
            active.shared.accepting.store(false, Ordering::Release);
            self.inner.ready.store(false, Ordering::Release);
            active.shutdown.take()
        };
        if let Some(shutdown) = shutdown {
            let _ = shutdown.send(());
        }
        Ok(())
    }

    pub fn stop(&self) -> Result<(), HttpError> {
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
                .ok_or(HttpError::NotRunning)?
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
            Some(Err(_)) => Err(HttpError::Runtime(
                "HTTP runtime thread panicked".to_owned(),
            )),
            _ => Ok(()),
        }
    }

    pub fn set_ready(&self, ready: bool) -> Result<(), HttpError> {
        let lifecycle = lock(&self.inner.lifecycle);
        if lifecycle.state != HttpServerState::Running {
            return Err(HttpError::NotRunning);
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
            ready: lifecycle.state == HttpServerState::Running
                && self.inner.ready.load(Ordering::Acquire),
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

    #[cfg(feature = "ffi")]
    pub fn register_pump_callback(&self, callback: Option<HttpPumpCallback>) {
        *lock(&self.inner.pump_callback) = callback;
    }

    #[cfg(feature = "ffi")]
    fn pump_callback(&self) -> Option<HttpPumpCallback> {
        *lock(&self.inner.pump_callback)
    }

    pub fn try_next_request(&self) -> Result<Option<HttpRequest>, HttpError> {
        let shared = self.active_shared()?;
        shared.try_next()
    }

    pub fn request_probe(&self) -> Result<Option<RequestProbe>, HttpError> {
        let shared = self.active_shared()?;
        Ok(shared.probe())
    }

    pub fn copy_next_request(
        &self,
        generation: u64,
        request_id: u64,
        output: &mut [u8],
    ) -> Result<usize, HttpError> {
        let shared = self.active_shared()?;
        if shared.generation != generation {
            return Err(HttpError::RequestChanged);
        }
        shared.copy_next(generation, request_id, output)
    }

    pub fn drain_aborted_requests(
        &self,
        output: &mut [RequestAborted],
    ) -> Result<usize, HttpError> {
        let shared = self.active_shared()?;
        Ok(shared.drain_aborted(output))
    }

    pub fn complete(
        &self,
        generation: u64,
        request_id: u64,
        response: HttpResponse,
    ) -> Result<(), HttpError> {
        let shared = self
            .active_shared()
            .map_err(|_| HttpError::StaleCompletion)?;
        if shared.generation != generation {
            return Err(HttpError::StaleCompletion);
        }
        shared.complete(request_id, response)
    }

    #[cfg(feature = "ffi")]
    pub(crate) fn completion_wire_limits(
        &self,
        generation: u64,
        request_id: u64,
    ) -> Result<(usize, usize, usize), HttpError> {
        let shared = self
            .active_shared()
            .map_err(|_| HttpError::StaleCompletion)?;
        if shared.generation != generation {
            return Err(HttpError::StaleCompletion);
        }
        let bridge = lock(&shared.bridge);
        if !bridge
            .responders
            .get(&request_id)
            .is_some_and(|responder| responder.claimed)
        {
            return Err(HttpError::StaleCompletion);
        }
        let header_frame_bytes = 12usize
            .checked_add(
                shared
                    .limits
                    .max_response_headers
                    .checked_mul(8)
                    .ok_or_else(|| {
                        HttpError::InvalidConfig("response header frame limit overflow".to_owned())
                    })?,
            )
            .and_then(|value| value.checked_add(shared.limits.max_response_header_bytes))
            .ok_or_else(|| {
                HttpError::InvalidConfig("response header frame limit overflow".to_owned())
            })?;
        Ok((
            header_frame_bytes,
            shared.limits.max_response_headers,
            shared.limits.max_response_body_bytes,
        ))
    }

    fn active_shared(&self) -> Result<Arc<RunShared>, HttpError> {
        lock(&self.inner.lifecycle)
            .active
            .as_ref()
            .map(|active| active.shared.clone())
            .ok_or(HttpError::NotRunning)
    }
}

impl Default for HttpServer {
    fn default() -> Self {
        Self::new()
    }
}

pub struct HttpPlugin {
    server: HttpServer,
}

impl HttpPlugin {
    pub fn new() -> Self {
        Self {
            server: HttpServer::new(),
        }
    }

    pub fn server(&self) -> HttpServer {
        self.server.clone()
    }
}

impl Default for HttpPlugin {
    fn default() -> Self {
        Self::new()
    }
}

impl Plugin for HttpPlugin {
    fn build(&self, app: &mut App) {
        assert!(
            app.world.get_resource::<HttpServer>().is_none(),
            "HttpPlugin can install only one HttpServer per World"
        );
        app.add_resource(self.server.clone());
        #[cfg(feature = "ffi")]
        app.add_exclusive_system_to_set(Phase::EarlyUpdate, "http_managed_pump", pump_managed_http);
        let server = self.server.clone();
        app.add_shutdown_hook("http-server", move |_world| {
            if server.status().state != HttpServerState::Stopped {
                server.stop().map_err(|error| error.to_string())?;
            }
            Ok(())
        });
    }
}

#[cfg(feature = "ffi")]
fn pump_managed_http(world: &mut World) {
    let callback = world
        .get_resource::<HttpServer>()
        .and_then(HttpServer::pump_callback);
    let Some(callback) = callback else {
        return;
    };
    let Some(scope) = world
        .get_resource::<acacia_scripting_core::ScriptDispatchScope>()
        .copied()
    else {
        tracing::error!("HTTP managed pump requires ScriptDispatchScope");
        return;
    };
    let mut callback_status = None;
    let mut pump = |_world: &mut World| {
        let status = unsafe { callback() };
        callback_status = Some(status);
        if status != 0 {
            acacia_scripting_core::script_fatal::report(
                acacia_scripting_core::script_fatal::EngineAccessFatal {
                    violation: acacia_scripting_core::script_fatal::EngineAccessViolation::Unknown,
                    entity_bits: 0,
                    script_type_id: 0,
                    message: format!("HTTP managed pump returned fatal status {status}"),
                },
            );
        }
    };
    let scope_result =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scope.run(world, &mut pump)));
    drop(pump);
    let accepted = match scope_result {
        Ok(accepted) => accepted,
        Err(_) => {
            if acacia_scripting_core::managed_dispatch::is_managed_dispatch_poisoned(world) {
                acacia_scripting_core::managed_dispatch::bail_if_managed_dispatch_failed(world);
            }
            tracing::error!("HTTP managed pump panicked");
            return;
        }
    };
    match callback_status {
        Some(0) => {}
        Some(status) => tracing::error!(status, "HTTP managed pump returned an error"),
        None if accepted => {
            tracing::error!("HTTP managed pump ScriptDispatchScope omitted the callback");
        }
        None => tracing::error!("HTTP managed pump ScriptDispatchScope rejected the callback"),
    }
}

fn server_thread_main(
    std_listener: StdTcpListener,
    shared: Arc<RunShared>,
    shutdown: oneshot::Receiver<()>,
    shutdown_grace: Duration,
    startup: std_mpsc::SyncSender<Result<(), String>>,
) {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_io()
        .enable_time()
        .thread_name("acacia-http-worker")
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = startup.send(Err(error.to_string()));
            return;
        }
    };
    let runtime_guard = runtime.enter();
    let listener = match TcpListener::from_std(std_listener) {
        Ok(listener) => listener,
        Err(error) => {
            let _ = startup.send(Err(error.to_string()));
            return;
        }
    };
    let connection_permits = Arc::new(tokio::sync::Semaphore::new(shared.limits.max_connections));
    drop(runtime_guard);
    if startup.send(Ok(())).is_err() {
        return;
    }
    runtime.block_on(serve(
        listener,
        shared,
        shutdown,
        shutdown_grace,
        connection_permits,
    ));
}

async fn serve(
    listener: TcpListener,
    shared: Arc<RunShared>,
    mut shutdown: oneshot::Receiver<()>,
    shutdown_grace: Duration,
    connection_permits: Arc<tokio::sync::Semaphore>,
) {
    let mut builder = ConnectionBuilder::new(TokioExecutor::new());
    let parser_header_limit = shared
        .limits
        .max_request_header_bytes
        .saturating_add(shared.limits.max_request_target_bytes)
        .saturating_add(shared.limits.max_request_headers.saturating_mul(32))
        .max(8 * 1024);
    {
        let mut http1 = builder.http1();
        http1
            .timer(TokioTimer::new())
            .header_read_timeout(shared.limits.request_timeout)
            .max_buf_size(parser_header_limit);
        if shared.limits.max_request_headers > 100 {
            http1.max_headers(shared.limits.max_request_headers);
        }
    }
    builder
        .http2()
        .max_header_list_size(parser_header_limit.min(u32::MAX as usize) as u32);
    let graceful = GracefulShutdown::new();

    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            accepted = listener.accept() => {
                let Ok((stream, remote_addr)) = accepted else {
                    if shared.accepting.load(Ordering::Acquire) {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                        continue;
                    }
                    break;
                };
                let Ok(connection_permit) = connection_permits.clone().try_acquire_owned() else {
                    shared.stats.rejected_connections.fetch_add(1, Ordering::Relaxed);
                    drop(stream);
                    continue;
                };
                shared.stats.accepted_connections.fetch_add(1, Ordering::Relaxed);
                shared.stats.active_connections.fetch_add(1, Ordering::Relaxed);
                let request_shared = shared.clone();
                let service = service_fn(move |request| {
                    handle_request(request, remote_addr, request_shared.clone())
                });
                let connection = builder
                    .serve_connection_with_upgrades(TokioIo::new(stream), service)
                    .into_owned();
                let connection = graceful.watch(connection);
                let active_connection = ActiveConnectionGuard {
                    stats: shared.stats.clone(),
                };
                tokio::spawn(async move {
                    let _active_connection = active_connection;
                    let _connection_permit = connection_permit;
                    if let Err(error) = connection.await {
                        tracing::debug!(%remote_addr, %error, "HTTP connection closed with an error");
                    }
                });
            }
        }
    }

    shared.accepting.store(false, Ordering::Release);
    drop(listener);
    if tokio::time::timeout(shutdown_grace, graceful.shutdown())
        .await
        .is_err()
    {
        shared.abort_all();
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    shared.abort_all();
}

async fn handle_request(
    request: Request<Incoming>,
    remote_addr: SocketAddr,
    shared: Arc<RunShared>,
) -> Result<HttpResult, Infallible> {
    shared
        .stats
        .received_requests
        .fetch_add(1, Ordering::Relaxed);
    let method = request.method().clone();
    let canonical_path = match CanonicalPath::parse(request.uri().path()) {
        Ok(path) => path,
        Err(()) => {
            return Ok(reject(
                &shared,
                StatusCode::BAD_REQUEST,
                "request path is malformed",
            ));
        }
    };
    if let Some(operational_route) = canonical_path.operational_route() {
        return Ok(built_in_response(&method, operational_route, &shared));
    }
    if !shared.accepting.load(Ordering::Acquire) {
        shared
            .stats
            .rejected_requests
            .fetch_add(1, Ordering::Relaxed);
        return Ok(plain_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "server is draining",
        ));
    }
    if !shared.begin_request() {
        return Ok(plain_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "request concurrency limit reached",
        ));
    }
    let _active_request = ActiveRequestGuard {
        shared: shared.clone(),
    };

    let response = handle_admitted_request(request, remote_addr, canonical_path, &shared).await;
    Ok(response)
}

async fn handle_admitted_request(
    request: Request<Incoming>,
    remote_addr: SocketAddr,
    canonical_path: CanonicalPath,
    shared: &Arc<RunShared>,
) -> HttpResult {
    let deadline = tokio::time::Instant::now() + shared.limits.request_timeout;
    let method = request.method().clone();
    let target = request.uri().path_and_query().map_or_else(
        || request.uri().path().to_owned(),
        |value| value.as_str().to_owned(),
    );
    if target.len() > shared.limits.max_request_target_bytes {
        return reject(
            shared,
            StatusCode::URI_TOO_LONG,
            "request target is too large",
        );
    }
    let headers = request.headers().clone();
    if headers.len() > shared.limits.max_request_headers
        || header_bytes(&headers) > shared.limits.max_request_header_bytes
    {
        return reject(
            shared,
            StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE,
            "request headers are too large",
        );
    }
    let declared_body_bytes = declared_content_length(&headers);
    if declared_body_bytes.is_some_and(|length| length > shared.limits.max_request_body_bytes) {
        return reject(
            shared,
            StatusCode::PAYLOAD_TOO_LARGE,
            "request body is too large",
        );
    }

    let (route_id, execution, params) = match shared.routes.resolve(&method, &canonical_path) {
        Resolution::Match(route, params) => (route.id, route.execution, params),
        Resolution::MethodNotAllowed(methods) => {
            let allow = methods
                .iter()
                .map(Method::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            let mut response = reject(shared, StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
            if let Ok(value) = HeaderValue::from_str(&allow) {
                response.headers_mut().insert(ALLOW, value);
            }
            return response;
        }
        Resolution::NotFound => {
            return reject(shared, StatusCode::NOT_FOUND, "route not found");
        }
    };

    let metadata_cost = request_metadata_cost(&method, &target, remote_addr, &headers, &params);
    let mut ingress = shared.ingress.reservation();
    if !ingress.try_grow(metadata_cost)
        || declared_body_bytes.is_some_and(|bytes| !ingress.try_grow(bytes))
    {
        return reject(
            shared,
            StatusCode::SERVICE_UNAVAILABLE,
            "pending request byte limit reached",
        );
    }

    let body = match tokio::time::timeout_at(
        deadline,
        read_body(
            request.into_body(),
            shared.limits.max_request_body_bytes,
            &mut ingress,
            declared_body_bytes.unwrap_or(0),
        ),
    )
    .await
    {
        Ok(Ok(body)) => body,
        Ok(Err(BodyReadError::TooLarge)) => {
            return reject(
                shared,
                StatusCode::PAYLOAD_TOO_LARGE,
                "request body is too large",
            );
        }
        Ok(Err(BodyReadError::Backpressure)) => {
            return reject(
                shared,
                StatusCode::SERVICE_UNAVAILABLE,
                "pending request byte limit reached",
            );
        }
        Ok(Err(BodyReadError::Invalid)) => {
            return reject(shared, StatusCode::BAD_REQUEST, "invalid request body");
        }
        Err(_) => {
            shared
                .stats
                .timed_out_requests
                .fetch_add(1, Ordering::Relaxed);
            return plain_response(StatusCode::REQUEST_TIMEOUT, "request body timed out");
        }
    };
    let cost = metadata_cost
        .checked_add(body.len())
        .expect("accepted ingress cost must fit usize");
    ingress.shrink_to(cost);
    debug_assert_eq!(ingress.bytes(), cost);
    let (request_id, receiver) = match shared.enqueue(
        HttpRequestDraft {
            route_id,
            execution,
            method,
            target,
            remote_addr,
            headers,
            params,
            body,
            deadline: deadline.into_std(),
        },
        cost,
    ) {
        Ok(pending) => pending,
        Err(HttpError::Backpressure) => {
            return reject(
                shared,
                StatusCode::SERVICE_UNAVAILABLE,
                "pending request limit reached",
            );
        }
        Err(error) => {
            tracing::error!(%error, "failed to enqueue HTTP request");
            return reject(
                shared,
                StatusCode::INTERNAL_SERVER_ERROR,
                "request could not be scheduled",
            );
        }
    };
    let _pending_request = PendingRequestGuard {
        shared: shared.clone(),
        request_id,
        cost,
        _ingress: ingress,
    };

    let response = match tokio::time::timeout_at(deadline, receiver).await {
        Ok(Ok(response)) => {
            shared
                .stats
                .completed_requests
                .fetch_add(1, Ordering::Relaxed);
            shared
                .stats
                .response_bytes
                .fetch_add(response.body.len() as u64, Ordering::Relaxed);
            into_hyper_response(response)
        }
        Ok(Err(_)) => service_unavailable_hyper_response(),
        Err(_) => {
            shared
                .stats
                .timed_out_requests
                .fetch_add(1, Ordering::Relaxed);
            plain_response(StatusCode::GATEWAY_TIMEOUT, "request handler timed out")
        }
    };
    response
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BodyReadError {
    Invalid,
    TooLarge,
    Backpressure,
}

async fn read_body(
    mut body: Incoming,
    max_bytes: usize,
    ingress: &mut IngressReservation,
    pre_reserved_body_bytes: usize,
) -> Result<Bytes, BodyReadError> {
    let mut bytes = BytesMut::new();
    let mut accounted_body_bytes = pre_reserved_body_bytes;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| BodyReadError::Invalid)?;
        if let Ok(data) = frame.into_data() {
            let Some(total) = bytes.len().checked_add(data.len()) else {
                return Err(BodyReadError::TooLarge);
            };
            if total > max_bytes {
                return Err(BodyReadError::TooLarge);
            }
            if total > accounted_body_bytes {
                let additional = total - accounted_body_bytes;
                if !ingress.try_grow(additional) {
                    return Err(BodyReadError::Backpressure);
                }
                accounted_body_bytes = total;
            }
            bytes.extend_from_slice(&data);
        }
    }
    Ok(bytes.freeze())
}

fn built_in_response(method: &Method, route: OperationalRoute, shared: &RunShared) -> HttpResult {
    if *method != Method::GET {
        let mut response = plain_response(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
        response
            .headers_mut()
            .insert(ALLOW, HeaderValue::from_static("GET"));
        return response;
    }
    match route {
        OperationalRoute::Live => plain_response(StatusCode::OK, "live"),
        OperationalRoute::Ready
            if shared.accepting.load(Ordering::Acquire) && shared.ready.load(Ordering::Acquire) =>
        {
            plain_response(StatusCode::OK, "ready")
        }
        OperationalRoute::Ready => plain_response(StatusCode::SERVICE_UNAVAILABLE, "not ready"),
        OperationalRoute::Metrics => {
            let stats = shared.stats.snapshot();
            let body = format_metrics(stats);
            let mut response = plain_response(StatusCode::OK, &body);
            response.headers_mut().insert(
                CONTENT_TYPE,
                HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
            );
            response
        }
    }
}

fn reject(shared: &RunShared, status: StatusCode, message: &str) -> HttpResult {
    shared
        .stats
        .rejected_requests
        .fetch_add(1, Ordering::Relaxed);
    plain_response(status, message)
}

fn plain_response(status: StatusCode, message: &str) -> HttpResult {
    let bytes = Bytes::copy_from_slice(message.as_bytes());
    let mut response = Response::new(Full::new(bytes));
    *response.status_mut() = status;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

fn service_unavailable_response() -> HttpResponse {
    HttpResponse::new(StatusCode::SERVICE_UNAVAILABLE, "server is draining")
}

fn service_unavailable_hyper_response() -> HttpResult {
    into_hyper_response(service_unavailable_response())
}

fn into_hyper_response(response: HttpResponse) -> HttpResult {
    let mut result = Response::new(Full::new(response.body));
    *result.status_mut() = response.status;
    *result.headers_mut() = response.headers;
    result
}

fn validate_response(limits: &HttpLimits, response: &HttpResponse) -> Result<(), HttpError> {
    if response.status.is_informational() {
        return Err(HttpError::InvalidResponse(
            "informational statuses cannot be a final handler response".to_owned(),
        ));
    }
    if matches!(
        response.status,
        StatusCode::NO_CONTENT | StatusCode::NOT_MODIFIED
    ) && !response.body.is_empty()
    {
        return Err(HttpError::InvalidResponse(format!(
            "status {} cannot carry a response body",
            response.status
        )));
    }
    if response.headers.len() > limits.max_response_headers {
        return Err(HttpError::InvalidResponse(format!(
            "response has more than {} headers",
            limits.max_response_headers
        )));
    }
    if header_bytes(&response.headers) > limits.max_response_header_bytes {
        return Err(HttpError::InvalidResponse(format!(
            "response headers exceed {} bytes",
            limits.max_response_header_bytes
        )));
    }
    if response.body.len() > limits.max_response_body_bytes {
        return Err(HttpError::InvalidResponse(format!(
            "response body exceeds {} bytes",
            limits.max_response_body_bytes
        )));
    }
    for name in [
        "connection",
        "content-length",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ] {
        if response.headers.contains_key(name) {
            return Err(HttpError::InvalidResponse(format!(
                "{name} is owned by the HTTP server"
            )));
        }
    }
    Ok(())
}

fn declared_content_length(headers: &HeaderMap) -> Option<usize> {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
}

fn header_bytes(headers: &HeaderMap) -> usize {
    headers
        .iter()
        .map(|(name, value)| name.as_str().len().saturating_add(value.as_bytes().len()))
        .sum()
}

fn request_metadata_cost(
    method: &Method,
    target: &str,
    remote_addr: SocketAddr,
    headers: &HeaderMap,
    params: &[RouteParam],
) -> usize {
    method
        .as_str()
        .len()
        .saturating_add(target.len())
        .saturating_add(remote_addr.to_string().len())
        .saturating_add(header_bytes(headers))
        .saturating_add(
            params
                .iter()
                .map(|param| param.name.len().saturating_add(param.value.len()))
                .sum::<usize>(),
        )
}

fn update_peak(counter: &AtomicU64, value: u64) {
    let mut observed = counter.load(Ordering::Relaxed);
    while value > observed {
        match counter.compare_exchange_weak(observed, value, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => observed = actual,
        }
    }
}

fn format_metrics(stats: HttpStats) -> String {
    format!(
        concat!(
            "acacia_http_accepted_connections_total {}\n",
            "acacia_http_active_connections {}\n",
            "acacia_http_rejected_connections_total {}\n",
            "acacia_http_received_requests_total {}\n",
            "acacia_http_accepted_requests_total {}\n",
            "acacia_http_completed_requests_total {}\n",
            "acacia_http_rejected_requests_total {}\n",
            "acacia_http_timed_out_requests_total {}\n",
            "acacia_http_aborted_requests_total {}\n",
            "acacia_http_active_requests {}\n",
            "acacia_http_pending_requests {}\n",
            "acacia_http_pending_bytes {}\n",
            "acacia_http_queued_requests {}\n"
        ),
        stats.accepted_connections,
        stats.active_connections,
        stats.rejected_connections,
        stats.received_requests,
        stats.accepted_requests,
        stats.completed_requests,
        stats.rejected_requests,
        stats.timed_out_requests,
        stats.aborted_requests,
        stats.active_requests,
        stats.pending_requests,
        stats.pending_bytes,
        stats.queued_requests,
    )
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_is_inert_until_start() {
        let mut app = App::new();
        app.add_plugin(HttpPlugin::new());
        let server = app.world.resource::<HttpServer>();
        assert_eq!(server.status().state, HttpServerState::Stopped);
    }

    #[test]
    fn response_limits_reject_transport_owned_headers() {
        let mut response = HttpResponse::new(StatusCode::OK, "hello");
        response
            .headers
            .insert(CONTENT_LENGTH, HeaderValue::from_static("5"));
        assert!(matches!(
            validate_response(&HttpLimits::default(), &response),
            Err(HttpError::InvalidResponse(_))
        ));

        response.headers.remove(CONTENT_LENGTH);
        response
            .headers
            .insert(http::header::CONNECTION, HeaderValue::from_static("close"));
        assert!(matches!(
            validate_response(&HttpLimits::default(), &response),
            Err(HttpError::InvalidResponse(_))
        ));
    }

    #[test]
    fn ingress_reservations_are_atomic_and_release_exactly_once() {
        let budget = IngressBudget::new(10);
        let mut first = budget.reservation();
        let mut second = budget.reservation();

        assert!(first.try_grow(6));
        assert!(second.try_grow(4));
        assert_eq!(budget.reserved_bytes(), 10);
        assert!(!second.try_grow(1));
        assert_eq!(second.bytes(), 4);
        assert_eq!(budget.reserved_bytes(), 10);

        first.shrink_to(3);
        assert_eq!(budget.reserved_bytes(), 7);
        assert!(second.try_grow(3));
        assert_eq!(budget.reserved_bytes(), 10);

        drop(first);
        assert_eq!(budget.reserved_bytes(), 7);
        drop(second);
        assert_eq!(budget.reserved_bytes(), 0);
    }
}
