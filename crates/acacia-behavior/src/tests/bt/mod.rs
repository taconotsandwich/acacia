mod composites;
mod decorators;
mod leaves_run;

use crate::{AbortPolicy, BtNode, BtNodeKind, LayerStatus, LeafId, ParallelPolicy, RegionId};

use super::{BtCompletion, BtRegionRuntime, BtRequest, BtResponse};

pub(super) fn sequence(children: Vec<BtNode>) -> BtNode {
    node(BtNodeKind::Sequence, children)
}

pub(super) fn selector(children: Vec<BtNode>) -> BtNode {
    node(BtNodeKind::Selector, children)
}

pub(super) fn parallel(policy: ParallelPolicy, children: Vec<BtNode>) -> BtNode {
    let mut value = node(BtNodeKind::Parallel, children);
    value.parallel_policy = policy;
    value
}

pub(super) fn invert(child: BtNode) -> BtNode {
    node(BtNodeKind::Invert, vec![child])
}

pub(super) fn repeat(count: i32, child: BtNode) -> BtNode {
    let mut value = node(BtNodeKind::Repeat, vec![child]);
    value.repeat_count = count;
    value
}

pub(super) fn cooldown(seconds: f32, child: BtNode) -> BtNode {
    let mut value = node(BtNodeKind::Cooldown, vec![child]);
    value.seconds = seconds;
    value
}

pub(super) fn timeout(seconds: f32, child: BtNode) -> BtNode {
    let mut value = node(BtNodeKind::Timeout, vec![child]);
    value.seconds = seconds;
    value
}

pub(super) fn guard(leaf: usize, policy: AbortPolicy, child: BtNode) -> BtNode {
    let mut value = node(BtNodeKind::Guard, vec![child]);
    value.leaf = Some(LeafId::from_index(leaf));
    value.abort_policy = policy;
    value
}

pub(super) fn wait(seconds: f32) -> BtNode {
    let mut value = node(BtNodeKind::Wait, Vec::new());
    value.seconds = seconds;
    value
}

pub(super) fn task(leaf: usize) -> BtNode {
    let mut value = node(BtNodeKind::Task, Vec::new());
    value.leaf = Some(LeafId::from_index(leaf));
    value
}

pub(super) fn condition(leaf: usize) -> BtNode {
    let mut value = node(BtNodeKind::Condition, Vec::new());
    value.leaf = Some(LeafId::from_index(leaf));
    value
}

pub(super) fn run(region: usize) -> BtNode {
    let mut value = node(BtNodeKind::Run, Vec::new());
    value.region = Some(RegionId::from_index(region));
    value
}

fn node(kind: BtNodeKind, children: Vec<BtNode>) -> BtNode {
    BtNode {
        kind,
        children,
        leaf: None,
        region: None,
        parallel_policy: ParallelPolicy::RequireOne,
        abort_policy: AbortPolicy::None,
        repeat_count: -1,
        seconds: 0.0,
    }
}

pub(super) fn tick<F>(
    runtime: &mut BtRegionRuntime,
    delta_time: f32,
    handler: F,
) -> (LayerStatus, Vec<BtRequest>)
where
    F: FnMut(BtRequest) -> BtResponse,
{
    let request = runtime.begin_tick(delta_time).expect("tick should begin");
    let (completion, requests) = drive(runtime, request, handler);
    let BtCompletion::Tick(status) = completion else {
        panic!("tick completed as teardown");
    };
    (status, requests)
}

pub(super) fn abort<F>(runtime: &mut BtRegionRuntime, handler: F) -> Vec<BtRequest>
where
    F: FnMut(BtRequest) -> BtResponse,
{
    let request = runtime.begin_abort();
    let (completion, requests) = drive(runtime, request, handler);
    assert_eq!(completion, BtCompletion::Abort);
    requests
}

pub(super) fn reset<F>(runtime: &mut BtRegionRuntime, handler: F) -> Vec<BtRequest>
where
    F: FnMut(BtRequest) -> BtResponse,
{
    let request = runtime.begin_reset();
    let (completion, requests) = drive(runtime, request, handler);
    assert_eq!(completion, BtCompletion::Reset);
    requests
}

fn drive<F>(
    runtime: &mut BtRegionRuntime,
    mut request: BtRequest,
    mut handler: F,
) -> (BtCompletion, Vec<BtRequest>)
where
    F: FnMut(BtRequest) -> BtResponse,
{
    let mut requests = Vec::new();
    loop {
        requests.push(request);
        if let BtRequest::Complete(completion) = request {
            return (completion, requests);
        }
        request = runtime
            .resume(handler(request))
            .expect("response should match request");
    }
}

pub(super) fn complete_requests(requests: &[BtRequest]) -> &[BtRequest] {
    &requests[..requests.len() - 1]
}
