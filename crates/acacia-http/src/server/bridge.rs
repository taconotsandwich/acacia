use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bytes::Bytes;
use http::{HeaderMap, Method};
use tokio::sync::oneshot;

use crate::route::{ExecutionKind, RouteId, RouteParam, RouteTable};
use crate::{HttpError, HttpLimits};

use super::response::{service_unavailable_response, validate_response};
use super::{lock, HttpRequest, HttpResponse, HttpStats, RequestAborted, RequestProbe};

#[derive(Default)]
pub(super) struct StatsAtomic {
    generation: AtomicU64,
    pub(super) accepted_connections: AtomicU64,
    pub(super) active_connections: AtomicU64,
    pub(super) rejected_connections: AtomicU64,
    pub(super) received_requests: AtomicU64,
    accepted_requests: AtomicU64,
    pub(super) completed_requests: AtomicU64,
    pub(super) rejected_requests: AtomicU64,
    pub(super) timed_out_requests: AtomicU64,
    aborted_requests: AtomicU64,
    request_bytes: AtomicU64,
    pub(super) response_bytes: AtomicU64,
    active_requests: AtomicU64,
    pending_requests: AtomicU64,
    pending_bytes: AtomicU64,
    queued_requests: AtomicU64,
    peak_pending_requests: AtomicU64,
    peak_pending_bytes: AtomicU64,
}

impl StatsAtomic {
    pub(super) fn reset(&self, generation: u64) {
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

    pub(super) fn snapshot(&self) -> HttpStats {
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

    pub(super) fn clear_instantaneous(&self) {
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

pub(super) struct Admission {
    pub(super) active: usize,
    pub(super) pending: usize,
    pub(super) pending_bytes: usize,
}

pub(super) struct IngressBudget {
    capacity: usize,
    reserved: Mutex<usize>,
}

impl IngressBudget {
    pub(super) fn new(capacity: usize) -> Arc<Self> {
        Arc::new(Self {
            capacity,
            reserved: Mutex::new(0),
        })
    }

    pub(super) fn reservation(self: &Arc<Self>) -> IngressReservation {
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

pub(super) struct IngressReservation {
    budget: Arc<IngressBudget>,
    bytes: usize,
}

impl IngressReservation {
    pub(super) fn try_grow(&mut self, additional: usize) -> bool {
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

    pub(super) fn shrink_to(&mut self, bytes: usize) {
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

    pub(super) fn bytes(&self) -> usize {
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
pub(super) struct BridgeState {
    queue: VecDeque<PendingRequest>,
    responders: HashMap<u64, ResponderEntry>,
    aborted: VecDeque<RequestAborted>,
    abort_reservations: usize,
}

pub(super) struct HttpRequestDraft {
    pub(super) route_id: RouteId,
    pub(super) execution: ExecutionKind,
    pub(super) method: Method,
    pub(super) target: String,
    pub(super) remote_addr: SocketAddr,
    pub(super) headers: HeaderMap,
    pub(super) params: Vec<RouteParam>,
    pub(super) body: Bytes,
    pub(super) deadline: Instant,
}

pub(super) struct RunShared {
    pub(super) generation: u64,
    pub(super) routes: RouteTable,
    pub(super) limits: HttpLimits,
    pub(super) accepting: AtomicBool,
    pub(super) ready: Arc<AtomicBool>,
    pub(super) stats: Arc<StatsAtomic>,
    pub(super) admission: Mutex<Admission>,
    pub(super) ingress: Arc<IngressBudget>,
    pub(super) bridge: Mutex<BridgeState>,
    pub(super) next_request_id: AtomicU64,
}

impl RunShared {
    #[cfg(feature = "ffi")]
    pub(super) fn has_claimed_responder(&self, request_id: u64) -> bool {
        lock(&self.bridge)
            .responders
            .get(&request_id)
            .is_some_and(|responder| responder.claimed)
    }

    pub(super) fn begin_request(&self) -> bool {
        let mut admission = lock(&self.admission);
        if admission.active >= self.limits.max_concurrent_requests {
            self.stats.rejected_requests.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        admission.active += 1;
        self.stats.active_requests.fetch_add(1, Ordering::Relaxed);
        true
    }

    pub(super) fn end_request(&self) {
        let mut admission = lock(&self.admission);
        admission.active = admission.active.saturating_sub(1);
        self.stats.active_requests.fetch_sub(1, Ordering::Relaxed);
    }

    pub(super) fn enqueue(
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

    pub(super) fn finish_pending(&self, cost: usize) {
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

    pub(super) fn cancel(&self, request_id: u64) {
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

    pub(super) fn abort_all(&self) {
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

    pub(super) fn complete(
        &self,
        request_id: u64,
        response: HttpResponse,
    ) -> Result<(), HttpError> {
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

    pub(super) fn try_next(&self) -> Result<Option<HttpRequest>, HttpError> {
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

    pub(super) fn probe(&self) -> Option<RequestProbe> {
        let bridge = lock(&self.bridge);
        let request = &bridge.queue.front()?.request;
        Some(RequestProbe {
            generation: request.generation,
            request_id: request.request_id,
            required_bytes: crate::wire::encoded_request_len(request),
        })
    }

    pub(super) fn copy_next(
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

    pub(super) fn drain_aborted(&self, output: &mut [RequestAborted]) -> usize {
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

fn update_peak(counter: &AtomicU64, value: u64) {
    let mut observed = counter.load(Ordering::Relaxed);
    while value > observed {
        match counter.compare_exchange_weak(observed, value, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => observed = actual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::IngressBudget;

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
