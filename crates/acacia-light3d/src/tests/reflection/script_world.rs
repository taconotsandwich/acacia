use acacia_core::Entity;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ScriptCtx, Update, script};

use crate::error::Light3DError;
use crate::reflection::{ReflectionProbeMode, ReflectionProbeRequests};
use crate::script::ReflectionProbe;

#[script(access(call_write(ReflectionProbe)))]
#[derive(Clone, Default)]
struct CaptureRequester {
    result: Option<Result<(), Light3DError>>,
}

impl Update for CaptureRequester {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let entity = cx.entity();
        self.result = Some(ReflectionProbe::request_capture(cx, entity));
    }
}

#[script(access(call_read(ReflectionProbe)))]
#[derive(Clone, Default)]
struct ReadOnlyCaptureRequester {
    result: Option<Result<(), Light3DError>>,
}

impl Update for ReadOnlyCaptureRequester {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let entity = cx.entity();
        self.result = Some(ReflectionProbe::request_capture(cx, entity));
    }
}

fn harness_with(probe: Option<ReflectionProbe>) -> (ScriptHarness, Entity) {
    let mut harness = ScriptHarness::new();
    let entity = harness.spawn();
    if let Some(probe) = probe {
        harness.add_component(entity, probe);
    }
    harness.insert_resource(ReflectionProbeRequests::default());
    (harness, entity)
}

#[test]
fn request_capture_queues_realtime_probe_and_refuses_baked_and_missing() {
    let (mut harness, entity) = harness_with(Some(
        ReflectionProbe::default().with_mode(ReflectionProbeMode::Realtime),
    ));
    let baked = harness.spawn();
    harness.add_component(baked, ReflectionProbe::default().with_mode(ReflectionProbeMode::Baked));
    let bare = harness.spawn();

    let (rt_res, baked_res, bare_res) = harness.ctx(entity, |ctx| {
        (
            ReflectionProbe::request_capture(ctx, entity),
            ReflectionProbe::request_capture(ctx, baked),
            ReflectionProbe::request_capture(ctx, bare),
        )
    });
    assert_eq!(rt_res, Ok(()));
    assert_eq!(baked_res, Err(Light3DError::NotRealtimeProbe));
    assert_eq!(bare_res, Err(Light3DError::MissingReflectionProbe));

    let queued = harness.ctx(entity, |ctx| {
        let requests = ctx.resource::<ReflectionProbeRequests>().unwrap();
        (
            requests.contains(entity),
            requests.contains(baked),
            requests.contains(bare),
        )
    });
    assert_eq!(queued, (true, false, false));
}

#[test]
fn request_capture_fails_when_requests_resource_is_missing() {
    let mut harness = ScriptHarness::new();
    let entity = harness.spawn();
    harness.add_component(
        entity,
        ReflectionProbe::default().with_mode(ReflectionProbeMode::Realtime),
    );
    let result = harness.ctx(entity, |ctx| ReflectionProbe::request_capture(ctx, entity));
    assert_eq!(result, Err(Light3DError::MissingReflectionProbeRequests));
}

#[test]
fn declared_script_with_call_write_can_request_capture() {
    let (mut harness, entity) = harness_with(Some(
        ReflectionProbe::default().with_mode(ReflectionProbeMode::Realtime),
    ));
    harness.attach(entity, CaptureRequester::default());
    harness.update();
    let result = harness.script::<CaptureRequester, _>(entity, |script, _| script.result);
    assert_eq!(result, Some(Ok(())));
    let contains = harness.ctx(entity, |ctx| {
        ctx.resource::<ReflectionProbeRequests>().unwrap().contains(entity)
    });
    assert!(contains);
}

#[test]
#[should_panic(expected = "`acacia_light3d::ReadOnlyCaptureRequester::update` faulted in Update on ")]
fn declared_script_with_call_read_cannot_request_capture() {
    let (mut harness, entity) = harness_with(Some(
        ReflectionProbe::default().with_mode(ReflectionProbeMode::Realtime),
    ));
    harness.attach(entity, ReadOnlyCaptureRequester::default());
    harness.update();
}
