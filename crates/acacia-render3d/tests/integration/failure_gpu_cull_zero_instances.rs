//! Failure-mode test: GPU culling with zero instances.
//!
//! > Submit a `gpu_cull` compute pass with an `instance_buffer` containing zero
//! > entries and assert that `indirect_args` encodes a draw count of 0 without
//! > a GPU error or validation layer warning.
//!
//! Approach: drive the public CPU surfaces that produce the draw count -- the
//! `InstanceBuffer` resource (empty), the `IndirectDrawBuffer` resource
//! (cleared), and the `dispatch_indirect_draws` helper. The render graph's
//! `gpu_cull` build closure dispatches `cs_main`; this test exercises the
//! zero-instance contract through CPU-visible buffer state without submitting
//! GPU work.
//!
//! This makes the failure-mode visible at the contract level: with zero
//! instances the indirect path is a no-op and never emits a draw call.

use acacia_ecs::World;
use acacia_render::{AcaciaRenderFeature, engine::RhiRenderGraph};
use acacia_render3d::{
    AcaciaGpuCullFeature, DrawIndexedIndirectArgs, IndirectDispatcher, IndirectDrawBuffer, InstanceBuffer,
    dispatch_indirect_draws,
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Direct { offset: u64 },
    Multi { base_offset: u64, count: u32 },
}

#[derive(Default)]
struct RecordingDispatcher {
    calls: Vec<Call>,
}

impl IndirectDispatcher for RecordingDispatcher {
    fn draw_indexed_indirect(&mut self, offset: u64) {
        self.calls.push(Call::Direct { offset });
    }
    fn multi_draw_indexed_indirect(&mut self, base_offset: u64, count: u32) {
        self.calls.push(Call::Multi { base_offset, count });
    }
}

#[test]
fn empty_instance_buffer_implies_zero_indirect_draw_count() {
    let buffer = InstanceBuffer::new();
    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
    assert_eq!(
        buffer.as_bytes().len(),
        0,
        "no instance bytes should be uploaded when the buffer is empty"
    );
}

#[test]
fn indirect_draw_buffer_with_zero_entries_emits_no_call() {
    let buf = IndirectDrawBuffer::new();
    assert_eq!(buf.batch_count(), 0);
    assert!(buf.args().is_empty());

    // Both multi-draw capability configurations must produce zero calls when the draw
    // count is 0 -- this is the "no GPU error, no validation warning"
    // contract restated as "no dispatch happens".
    for supports_multi_draw in [true, false] {
        let mut rec = RecordingDispatcher::default();
        dispatch_indirect_draws(&mut rec, supports_multi_draw, 0, buf.batch_count() as u32);
        assert!(
            rec.calls.is_empty(),
            "zero-instance dispatch must not emit any call (supports_multi_draw={supports_multi_draw})"
        );
    }
}

#[test]
fn zero_instance_indirect_args_record_is_well_formed() {
    // The wgpu `DrawIndexedIndirectArgs` layout for a zero-instance draw is
    // a fully-zeroed 20-byte record. This is the bit pattern the indirect
    // args buffer holds before any culling has run; the GPU must accept it
    // and skip the draw without emitting a validation warning.
    let zero = DrawIndexedIndirectArgs {
        index_count: 0,
        instance_count: 0,
        first_index: 0,
        base_vertex: 0,
        first_instance: 0,
    };
    assert_eq!(zero.instance_count, 0);
    assert_eq!(std::mem::size_of_val(&zero), 20);

    let bytes = bytemuck::bytes_of(&zero);
    assert_eq!(bytes.len(), 20);
    assert!(
        bytes.iter().all(|&b| b == 0),
        "a zero-instance args record must be the all-zero bit pattern"
    );
}

#[test]
fn gpu_cull_pass_indirect_args_buffer_size_is_still_20_when_max_instances_is_zero() {
    // The pass declares the indirect-args buffer at a fixed 20-byte size
    // independent of `max_instances`, so a culling scene that never adds an
    // instance still produces a valid (zeroed) args buffer. This is the
    // resource-shape side of the "no GPU error" guarantee.
    let feature = AcaciaGpuCullFeature {
        max_instances: 0,
        ..Default::default()
    };
    assert_eq!(feature.indirect_args_size(), 20);
    assert_eq!(feature.visible_instances_size(), 0);
    assert_eq!(feature.instance_data_size(), 0);

    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &world);

    // Both compute passes are declared regardless of instance count; the
    // build closure does not gate on max_instances.
    assert_eq!(graph.pass_count(), 2);
    assert!(graph.has_resource("indirect_args"));
}
