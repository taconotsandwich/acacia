use acacia_rhi::*;
use objc2::{rc::Retained, runtime::ProtocolObject};
use objc2_metal::{MTLCommandBuffer, MTLCommandQueue, MTLDevice, MTLEvent, MTLSharedEvent};

use super::fixtures::{
    Work, assert_raw_resolve, assert_samples, initialize, open_device, query, read_completed,
    resolve, resolve_buffer, submit, submit_packets, transfer, write,
};
use crate::macos::device::MetalDevice;

#[derive(Clone, Copy)]
enum Pass {
    Render,
    Compute,
}

#[test]
fn uploads_before_render_beginning_only_sample() {
    sampled_pass(Pass::Render, true);
}

#[test]
fn uploads_before_render_end_only_sample() {
    sampled_pass(Pass::Render, false);
}

#[test]
fn uploads_before_compute_beginning_only_sample() {
    sampled_pass(Pass::Compute, true);
}

#[test]
fn uploads_before_compute_end_only_sample() {
    sampled_pass(Pass::Compute, false);
}

fn sampled_pass(pass: Pass, beginning: bool) {
    let Some(device) = open_device() else {
        return;
    };
    let work = Work::new(&device, 1);
    let writes = Some(TimestampWrites {
        query_set: work.query,
        beginning_of_pass: beginning.then_some(0),
        end_of_pass: (!beginning).then_some(0),
    });
    let render = matches!(pass, Pass::Render);
    let mut after = Vec::new();
    if render {
        after.push(resolve(work.occlusion, 0, 1, work.resolved, 0));
    }
    after.push(resolve(work.query, 0, 1, work.resolved, 256));
    let id = submit(
        &device,
        vec![
            transfer(work.initialization()),
            match pass {
                Pass::Render => work.render(writes),
                Pass::Compute => work.compute(writes),
            },
            transfer(after),
        ],
    );
    let cpu = read_completed(&device, work.query, 1, id);
    assert_samples(&cpu, 1);
    assert_raw_resolve(&device, work.resolved, id, &cpu.values, render);
    if !render {
        work.assert_compute(&device, id);
    }
}

#[test]
fn unprofiled_render_compute_precede_standalone_sampling() {
    let Some(device) = open_device() else {
        return;
    };
    let work = Work::new(&device, 2);
    let id = submit(
        &device,
        vec![
            transfer(work.initialization()),
            work.render(None),
            work.compute(None),
            transfer(vec![
                write(work.query, 0),
                write(work.query, 1),
                resolve(work.occlusion, 0, 1, work.resolved, 0),
                resolve(work.query, 0, 2, work.resolved, 256),
            ]),
        ],
    );
    let cpu = read_completed(&device, work.query, 2, id);
    assert_samples(&cpu, 2);
    assert!(cpu.values[1] >= cpu.values[0]);
    assert_raw_resolve(&device, work.resolved, id, &cpu.values, true);
    work.assert_compute(&device, id);
}

#[test]
fn repeated_sampling_and_resolve_boundaries_span_command_packets() {
    let Some(device) = open_device() else {
        return;
    };
    let query_set = query(&device, 4);
    let first = resolve_buffer(&device);
    let second = resolve_buffer(&device);
    let id = submit_packets(
        &device,
        vec![
            vec![transfer(vec![
                initialize(first),
                write(query_set, 0),
                write(query_set, 1),
            ])],
            vec![transfer(vec![resolve(query_set, 0, 2, first, 256)])],
            vec![transfer(vec![
                initialize(second),
                write(query_set, 2),
                write(query_set, 3),
            ])],
            vec![transfer(vec![resolve(query_set, 2, 2, second, 256)])],
        ],
    );
    let cpu = read_completed(&device, query_set, 4, id);
    assert_samples(&cpu, 4);
    assert!(cpu.values.windows(2).all(|pair| pair[1] >= pair[0]));
    assert_raw_resolve(&device, first, id, &cpu.values[..2], false);
    assert_raw_resolve(&device, second, id, &cpu.values[2..], false);
}

struct QueueGate {
    event: Retained<ProtocolObject<dyn MTLSharedEvent>>,
    _command_buffer: Retained<ProtocolObject<dyn MTLCommandBuffer>>,
}

impl QueueGate {
    fn new(device: &MetalDevice) -> Self {
        let event = device.native.newSharedEvent().expect("queue control event");
        let command_buffer = device.queue.commandBuffer().expect("queue control buffer");
        command_buffer
            .encodeWaitForEvent_value(ProtocolObject::<dyn MTLEvent>::from_ref(&*event), 1);
        command_buffer.commit();
        Self {
            event,
            _command_buffer: command_buffer,
        }
    }

    fn release(&self) {
        self.event.setSignaledValue(1);
    }
}

impl Drop for QueueGate {
    fn drop(&mut self) {
        self.release();
    }
}

#[test]
fn queued_producer_resolve_does_not_assume_cpu_completion() {
    let Some(device) = open_device() else {
        return;
    };
    let query_set = query(&device, 2);
    let resolved = resolve_buffer(&device);
    let gate = QueueGate::new(&device);
    let producer = submit(
        &device,
        vec![transfer(vec![
            initialize(resolved),
            write(query_set, 0),
            write(query_set, 1),
        ])],
    );
    assert!(
        device
            .read_timestamps(&TimestampReadback {
                query_set,
                range: 0..2,
                after: producer,
            })
            .unwrap()
            .is_none()
    );
    let consumer = submit(
        &device,
        vec![transfer(vec![resolve(query_set, 0, 2, resolved, 256)])],
    );
    assert!(
        device
            .read_timestamps(&TimestampReadback {
                query_set,
                range: 0..2,
                after: consumer,
            })
            .unwrap()
            .is_none()
    );
    gate.release();
    let cpu = read_completed(&device, query_set, 2, consumer);
    assert_samples(&cpu, 2);
    assert!(cpu.values[1] >= cpu.values[0]);
    assert_raw_resolve(&device, resolved, consumer, &cpu.values, false);
}
