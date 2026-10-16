use std::cell::Cell;

use super::*;
use crate::api::{BufferDescriptor, BufferUsages, CommandEncoderDescriptor};
use crate::test_helpers::try_init_gpu;
use crate::{BackendId, MemoryIntent};

/// A slot whose GPU use the test decides.
struct Slot {
    name: usize,
    busy: Cell<bool>,
}

fn slot(name: usize) -> Slot {
    Slot {
        name,
        busy: Cell::new(false),
    }
}

fn idle(slot: &Slot) -> Result<bool, GpuError> {
    Ok(!slot.busy.get())
}

fn never_made() -> Result<Slot, GpuError> {
    panic!("no slot should be made")
}

fn busy_all(slots: &FrameSlots<Slot>) {
    for slot in slots.iter() {
        slot.busy.set(true);
    }
}

#[test]
fn a_frame_keeps_its_slot_while_the_gpu_is_done_with_it() {
    let mut slots = FrameSlots::new(slot(0), 3);
    for _ in 0..4 {
        assert_eq!(slots.advance(idle, never_made).unwrap(), 0);
    }
    assert_eq!(slots.iter().count(), 1);
}

#[test]
fn slots_grow_while_every_one_is_busy_up_to_the_limit() {
    let mut slots = FrameSlots::new(slot(0), 3);
    for expected in 1..3 {
        busy_all(&slots);
        let index = slots.advance(idle, || Ok(slot(expected))).unwrap();
        // The index names the slot it handed out for as long as it lives, so
        // a caller can keep one bind group per index.
        assert_eq!((index, slots.current().name), (expected, expected));
    }
    // At the limit the frame keeps the slot it has; its writes then wait for
    // the GPU instead of landing in place.
    busy_all(&slots);
    assert_eq!(slots.advance(idle, never_made).unwrap(), 2);
    assert_eq!(slots.iter().count(), 3);
}

#[test]
fn a_busy_slot_hands_the_frame_to_an_idle_one() {
    let mut slots = FrameSlots::new(slot(0), 3);
    busy_all(&slots);
    slots.advance(idle, || Ok(slot(1))).unwrap();
    busy_all(&slots);
    slots.advance(idle, || Ok(slot(2))).unwrap();
    slots.iter().for_each(|slot| slot.busy.set(slot.name != 0));
    assert_eq!(slots.advance(idle, never_made).unwrap(), 0);
    assert_eq!(slots.current().name, 0);
    slots.iter().for_each(|slot| slot.busy.set(slot.name != 1));
    assert_eq!(slots.advance(idle, never_made).unwrap(), 1);
    assert_eq!(slots.current().name, 1);
}

#[test]
fn a_buffer_is_idle_once_the_gpu_is_done_with_it() {
    let Some(gpu) = try_init_gpu() else { return };
    // A backend that does not track buffer use reports every buffer busy.
    let tracked = gpu.backend().id != BackendId::WGPU;
    let descriptor = |usage| BufferDescriptor {
        label: Some("frame slot"),
        size: 256,
        usage,
    };
    let written = gpu
        .create_buffer_with_memory(
            &descriptor(BufferUsages::COPY_SRC | BufferUsages::COPY_DST),
            Some(MemoryIntent::CpuWriteOften),
        )
        .unwrap();
    let copied = gpu
        .create_buffer(&descriptor(BufferUsages::COPY_DST))
        .unwrap();
    assert_eq!(gpu.buffer_idle(&written).unwrap(), tracked);

    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("frame slot"),
    });
    encoder.copy_buffer_to_buffer(&written, 0, &copied, 0, 256);
    gpu.submit(encoder.finish()).unwrap();
    gpu.poll_wait().unwrap();
    assert_eq!(gpu.buffer_idle(&written).unwrap(), tracked);
}
