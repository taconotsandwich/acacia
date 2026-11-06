use std::time::Duration;

use crate::macos::resources::{DeferredResource, NativeQueryStorage};
use acacia_rhi::*;

#[path = "fixtures.rs"]
mod fixtures;
#[path = "pass_ordering.rs"]
mod pass_ordering;
use fixtures::{
    Work, assert_samples, initialize, open_device, query, read_buffer, read_completed, resolve,
    resolve_buffer, submit, transfer, write,
};

#[test]
fn native_render_compute_and_standalone_samples_match_raw_gpu_resolve() {
    render_compute_work(true);
}

#[test]
fn real_render_compute_and_occlusion_work_without_timestamps() {
    render_compute_work(false);
}

fn render_compute_work(with_timestamps: bool) {
    let Some(device) = open_device() else {
        return;
    };
    let work = Work::new(&device, 6);
    let mut before = work.initialization();
    let mut after = Vec::new();
    if with_timestamps {
        before.push(write(work.query, 0));
        after.push(write(work.query, 5));
    }
    after.push(resolve(work.occlusion, 0, 1, work.resolved, 0));
    if with_timestamps {
        after.push(resolve(work.query, 0, 6, work.resolved, 256));
    }
    let id = submit(
        &device,
        vec![
            transfer(before),
            work.render(with_timestamps.then_some(TimestampWrites {
                query_set: work.query,
                beginning_of_pass: Some(1),
                end_of_pass: Some(2),
            })),
            work.compute(with_timestamps.then_some(TimestampWrites {
                query_set: work.query,
                beginning_of_pass: Some(3),
                end_of_pass: Some(4),
            })),
            transfer(after),
        ],
    );
    if !with_timestamps {
        assert!(
            device
                .submissions
                .lock()
                .inflight
                .back()
                .unwrap()
                ._timestamp_event
                .is_none(),
            "ordinary rendering must not allocate a timestamp ordering event"
        );
    }
    let cpu = if with_timestamps {
        let cpu = read_completed(&device, work.query, 6, id);
        assert_samples(&cpu, 6);
        for (begin, end) in [(0, 5), (1, 2), (3, 4)] {
            assert!(
                cpu.values[end] >= cpu.values[begin],
                "counter interval {begin}..{end} ran backward"
            );
        }
        Some(cpu)
    } else {
        device.poll(PollMode::WaitFor(id)).unwrap();
        None
    };
    let bytes = read_buffer(&device, work.resolved, 0..304, id);
    assert!(
        u64::from_ne_bytes(bytes[..8].try_into().unwrap()) > 0,
        "timestamp support must preserve native occlusion queries"
    );
    assert!(
        bytes[8..256].iter().all(|value| *value == 0xA5),
        "resolve changed bytes before its destination offset"
    );
    if let Some(cpu) = cpu {
        assert_eq!(
            super::super::decode_results(&bytes[256..], 6).unwrap(),
            cpu.values
        );
    } else {
        assert!(bytes[256..].iter().all(|value| *value == 0xA5));
    }
    work.assert_compute(&device, id);
}

#[test]
fn six_standalone_samples_match_raw_gpu_resolve() {
    standalone_samples(true);
}

#[test]
fn six_standalone_samples_complete_without_gpu_resolve() {
    standalone_samples(false);
}

fn standalone_samples(with_gpu_resolve: bool) {
    let Some(device) = open_device() else {
        return;
    };
    let query_set = query(&device, 6);
    let resolved = resolve_buffer(&device);
    let mut commands = vec![initialize(resolved)];
    commands.extend((0..6).map(|index| write(query_set, index)));
    if with_gpu_resolve {
        commands.push(resolve(query_set, 0, 6, resolved, 256));
    }
    let id = submit(&device, vec![transfer(commands)]);
    let cpu = read_completed(&device, query_set, 6, id);
    assert_samples(&cpu, 6);
    assert!(cpu.values.windows(2).all(|pair| pair[1] >= pair[0]));
    let bytes = read_buffer(
        &device,
        resolved,
        0..if with_gpu_resolve { 304 } else { 512 },
        id,
    );
    if with_gpu_resolve {
        assert!(bytes[..256].iter().all(|value| *value == 0xA5));
        assert_eq!(
            super::super::decode_results(&bytes[256..], 6).unwrap(),
            cpu.values
        );
    } else {
        assert!(bytes.iter().all(|value| *value == 0xA5));
    }
}

#[test]
fn native_timestamp_requests_validate_type_range_and_submission() {
    let Some(device) = open_device() else {
        return;
    };
    let query_set = query(&device, 2);
    let id = submit(
        &device,
        vec![transfer(vec![write(query_set, 0), write(query_set, 1)])],
    );
    assert!(
        device
            .read_timestamps(&TimestampReadback {
                query_set,
                range: 0..3,
                after: id
            })
            .is_err()
    );
    assert!(
        device
            .read_timestamps(&TimestampReadback {
                query_set,
                range: 0..0,
                after: id
            })
            .is_err()
    );
    assert!(
        device
            .read_timestamps(&TimestampReadback {
                query_set,
                range: 0..2,
                after: SubmissionId::new(id.get() + 1).unwrap(),
            })
            .is_err()
    );
    let occlusion = device
        .create_query_set(&QuerySetDescriptor {
            label: None,
            ty: QueryType::Occlusion,
            count: 2,
        })
        .unwrap();
    assert!(
        device
            .read_timestamps(&TimestampReadback {
                query_set: occlusion,
                range: 0..2,
                after: id
            })
            .is_err()
    );
    let first = read_completed(&device, query_set, 2, id);
    let next = submit(
        &device,
        vec![transfer(vec![write(query_set, 0), write(query_set, 1)])],
    );
    assert!(
        device
            .read_timestamps(&TimestampReadback {
                query_set,
                range: 0..2,
                after: id
            })
            .is_err(),
        "a stale request must not read a later reuse of the same slots"
    );
    let second = read_completed(&device, query_set, 2, next);
    assert!(
        second.values[0] >= first.values[1],
        "reused slots must return the new completed submission"
    );
}

#[test]
fn completed_timestamps_do_not_wait_for_an_unrelated_later_submission() {
    use crate::macos::device::InflightSubmission;
    use objc2::{rc::Retained, runtime::ProtocolObject};
    use objc2_metal::{
        MTLCommandBuffer, MTLCommandBufferStatus, MTLCommandQueue, MTLDevice, MTLEvent,
        MTLSharedEvent,
    };

    struct Signal(Retained<ProtocolObject<dyn MTLSharedEvent>>);
    // SAFETY: Metal shared events are explicitly designed for signaling across CPU
    // threads and GPU queues. This owner retains the event and only atomically signals it.
    unsafe impl Send for Signal {}
    impl Signal {
        fn release(self) {
            self.0.setSignaledValue(1);
        }
    }

    let Some(device) = open_device() else {
        return;
    };
    let query_set = query(&device, 2);
    let first = submit(
        &device,
        vec![transfer(vec![write(query_set, 0), write(query_set, 1)])],
    );
    device.poll(PollMode::WaitFor(first)).unwrap();
    let event = device
        .native
        .newSharedEvent()
        .expect("shared event for controlled later work");
    let later_buffer = device.queue.commandBuffer().expect("later command buffer");
    later_buffer.encodeWaitForEvent_value(ProtocolObject::<dyn MTLEvent>::from_ref(&*event), 1);
    let later = {
        let mut state = device.submissions.lock();
        let id = SubmissionId::new(state.next_id).unwrap();
        state.next_id += 1;
        state.latest_submitted = Some(id);
        later_buffer.commit();
        state.inflight.push_back(InflightSubmission {
            id,
            command_buffer: later_buffer.clone(),
            staging: Vec::new(),
            _timestamp_event: None,
        });
        id
    };
    let (done, receive) = std::sync::mpsc::channel();
    let signal = Signal(event);
    let safety_release = std::thread::spawn(move || {
        // A broken implementation may wait for the later submission. Bound that
        // failure without a hang, while the correct path releases the gate immediately.
        let _ = receive.recv_timeout(Duration::from_secs(2));
        signal.release();
    });
    let pending = device.read_timestamps(&TimestampReadback {
        query_set,
        range: 0..2,
        after: later,
    });
    let result = device.read_timestamps(&TimestampReadback {
        query_set,
        range: 0..2,
        after: first,
    });
    let later_still_waiting = later_buffer.status() != MTLCommandBufferStatus::Completed;
    let _ = done.send(());
    safety_release.join().unwrap();
    device.poll(PollMode::WaitFor(later)).unwrap();
    assert!(
        later_still_waiting,
        "timestamp readback waited for deliberately gated unrelated GPU work"
    );
    assert!(
        pending.unwrap().is_none(),
        "readback must return pending while its requested submission is gated"
    );
    assert!(
        result.unwrap().is_some(),
        "the requested timestamp submission was already complete"
    );
}

#[test]
fn timestamp_storage_survives_destroy_until_its_submission_retires() {
    let Some(device) = open_device() else {
        return;
    };
    let query_set = query(&device, 2);
    let id = submit(
        &device,
        vec![transfer(vec![write(query_set, 0), write(query_set, 1)])],
    );
    device.destroy(ObjectHandle::QuerySet(query_set)).unwrap();
    assert!(device.query_sets.lock().get(query_set).is_err());
    assert!(device.deferred.lock().iter().any(|object| {
        object.retire_after == Some(id) && matches!(&object._resource,
            DeferredResource::QuerySet(query) if matches!(&query.storage, NativeQueryStorage::Timestamp(_)))
    }), "native counter storage must remain retained after its public handle is destroyed");
    device.poll(PollMode::WaitFor(id)).unwrap();
    assert!(device.deferred.lock().is_empty());
}
