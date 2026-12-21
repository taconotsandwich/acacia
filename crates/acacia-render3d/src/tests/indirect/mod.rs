use super::*;
use acacia_render::engine::NativeRenderFeature;

#[test]
fn draw_indexed_indirect_args_size() {
    assert_eq!(std::mem::size_of::<DrawIndexedIndirectArgs>(), 20);
}

#[test]
fn push_clear_batch_count() {
    let mut buf = IndirectDrawBuffer::new();
    assert_eq!(buf.batch_count(), 0);

    buf.push_batch(
        IndirectDrawBatch {
            args_index: 0,
            pipeline_key: 42,
            mesh_id: 1,
        },
        DrawIndexedIndirectArgs {
            index_count: 36,
            instance_count: 10,
            first_index: 0,
            base_vertex: 0,
            first_instance: 0,
        },
    );
    assert_eq!(buf.batch_count(), 1);
    assert_eq!(buf.args().len(), 1);
    assert_eq!(buf.args()[0].index_count, 36);
    assert_eq!(buf.args()[0].instance_count, 10);
    assert_eq!(buf.batches()[0].pipeline_key, 42);

    buf.push_batch(
        IndirectDrawBatch {
            args_index: 1,
            pipeline_key: 99,
            mesh_id: 2,
        },
        DrawIndexedIndirectArgs {
            index_count: 24,
            instance_count: 5,
            first_index: 0,
            base_vertex: 0,
            first_instance: 10,
        },
    );
    assert_eq!(buf.batch_count(), 2);

    buf.clear();
    assert_eq!(buf.batch_count(), 0);
    assert!(buf.args().is_empty());
    assert!(buf.batches().is_empty());
}

#[test]
fn args_as_bytes_length() {
    let mut buf = IndirectDrawBuffer::new();
    assert!(buf.args_as_bytes().is_empty());

    buf.push_batch(
        IndirectDrawBatch {
            args_index: 0,
            pipeline_key: 0,
            mesh_id: 0,
        },
        DrawIndexedIndirectArgs::default(),
    );
    assert_eq!(buf.args_as_bytes().len(), 20);
}

#[test]
fn push_draw_records_entity_offsets() {
    let mut buf = IndirectDrawBuffer::new();
    let offset = buf
        .push_draw(
            42,
            DrawIndexedIndirectArgs {
                index_count: 6,
                instance_count: 1,
                first_index: 0,
                base_vertex: 0,
                first_instance: 0,
            },
        )
        .unwrap();
    assert_eq!(offset, 0);
    assert_eq!(buf.offset_for_entity(42), Some(0));
    assert_eq!(buf.batch_count(), 1);
}

#[test]
fn identical_rebuild_does_not_require_another_upload() {
    let args = DrawIndexedIndirectArgs {
        index_count: 6,
        instance_count: 1,
        first_index: 0,
        base_vertex: 0,
        first_instance: 0,
    };
    let mut buffer = IndirectDrawBuffer::new();
    buffer.push_draw(42, args).unwrap();
    assert!(buffer.needs_upload());

    buffer.uploaded_args.clone_from(&buffer.args);
    buffer.clear();
    buffer.push_draw(42, args).unwrap();
    assert!(!buffer.needs_upload());

    buffer.clear();
    buffer
        .push_draw(
            42,
            DrawIndexedIndirectArgs {
                instance_count: 2,
                ..args
            },
        )
        .unwrap();
    assert!(buffer.needs_upload());
}

#[test]
fn indirect_feature_declares_args_buffer() {
    let feature = AcaciaIndirectDrawFeature::with_config(IndirectDrawConfig {
        max_draws: 8,
        compact_draws: true,
    });
    assert_eq!(feature.id(), "acacia::indirect_draw");
    assert_eq!(feature.name(), "Indirect Draw");
    assert_eq!(
        feature.description(),
        "Compacts visible draw commands into a GPU indirect argument buffer"
    );
    assert_eq!(feature.indirect_args_size(), 160);
    assert_eq!(
        feature.produces(),
        vec![PipelineSlot::Buffer("indirect_draw_args".into())]
    );
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DispatchCall {
    Single { offset: u64 },
    Multi { base_offset: u64, count: u32 },
}

#[derive(Default)]
struct TraceDispatcher {
    calls: Vec<DispatchCall>,
}

impl IndirectDispatcher for TraceDispatcher {
    fn draw_indexed_indirect(&mut self, offset: u64) {
        self.calls.push(DispatchCall::Single { offset });
    }
    fn multi_draw_indexed_indirect(&mut self, base_offset: u64, count: u32) {
        self.calls.push(DispatchCall::Multi { base_offset, count });
    }
}

#[test]
fn should_use_multi_draw_requires_feature_and_more_than_one_entry() {
    assert!(!should_use_multi_draw(true, 0));
    assert!(!should_use_multi_draw(true, 1));
    assert!(should_use_multi_draw(true, 2));
    assert!(should_use_multi_draw(true, 1_000));

    assert!(!should_use_multi_draw(false, 0));
    assert!(!should_use_multi_draw(false, 1));
    assert!(!should_use_multi_draw(false, 2));
    assert!(!should_use_multi_draw(false, 1_000));
}

#[test]
fn dispatch_zero_count_emits_no_calls() {
    let mut trace = TraceDispatcher::default();
    dispatch_indirect_draws(&mut trace, true, 0, 0);
    assert!(trace.calls.is_empty());

    let mut trace = TraceDispatcher::default();
    dispatch_indirect_draws(&mut trace, false, 0, 0);
    assert!(trace.calls.is_empty());
}

#[test]
fn dispatch_single_count_uses_direct_draw_regardless_of_feature() {
    for supports_multi_draw in [true, false] {
        let mut trace = TraceDispatcher::default();
        dispatch_indirect_draws(&mut trace, supports_multi_draw, 40, 1);
        assert_eq!(trace.calls, vec![DispatchCall::Single { offset: 40 }]);
    }
}

#[test]
fn dispatch_with_feature_collapses_to_single_multi_draw() {
    let mut trace = TraceDispatcher::default();
    dispatch_indirect_draws(&mut trace, true, 60, 4);
    assert_eq!(
        trace.calls,
        vec![DispatchCall::Multi {
            base_offset: 60,
            count: 4
        }]
    );
}

#[test]
fn dispatch_without_feature_emits_n_direct_draws_at_stride_offsets() {
    let base = 100;
    let count = 4u32;
    let mut trace = TraceDispatcher::default();
    dispatch_indirect_draws(&mut trace, false, base, count);
    assert_eq!(
        trace.calls,
        vec![
            DispatchCall::Single { offset: 100 },
            DispatchCall::Single { offset: 120 },
            DispatchCall::Single { offset: 140 },
            DispatchCall::Single { offset: 160 },
        ]
    );
    assert_eq!(INDIRECT_ARGS_STRIDE, 20);
}

#[test]
fn fallback_and_multi_path_cover_identical_buffer_ranges() {
    let base = 200;
    let count = 5u32;

    let mut fallback = TraceDispatcher::default();
    dispatch_indirect_draws(&mut fallback, false, base, count);

    let mut multi = TraceDispatcher::default();
    dispatch_indirect_draws(&mut multi, true, base, count);

    let fallback_byte_range: Vec<u64> = fallback
        .calls
        .iter()
        .map(|c| match c {
            DispatchCall::Single { offset } => *offset,
            DispatchCall::Multi { .. } => panic!("fallback path should not emit multi-draw"),
        })
        .collect();
    let expected: Vec<u64> = (0..u64::from(count)).map(|i| base + i * INDIRECT_ARGS_STRIDE).collect();
    assert_eq!(fallback_byte_range, expected);

    assert_eq!(multi.calls.len(), 1);
    match &multi.calls[0] {
        DispatchCall::Multi { base_offset, count: c } => {
            assert_eq!(*base_offset, base);
            assert_eq!(*c, count);
            let multi_range = (*base_offset)..(*base_offset + u64::from(*c) * INDIRECT_ARGS_STRIDE);
            let fallback_range_start = *fallback_byte_range.first().unwrap();
            let fallback_range_end = *fallback_byte_range.last().unwrap() + INDIRECT_ARGS_STRIDE;
            assert_eq!(multi_range.start, fallback_range_start);
            assert_eq!(multi_range.end, fallback_range_end);
        }
        DispatchCall::Single { .. } => panic!("multi path should emit a multi-draw"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CulledEvent {
    Bind(u32),
    Single(u64),
    Multi(u64, u32),
}

#[derive(Default)]
struct TraceCulledTarget {
    events: Vec<CulledEvent>,
}

impl IndirectDispatcher for TraceCulledTarget {
    fn draw_indexed_indirect(&mut self, offset: u64) {
        self.events.push(CulledEvent::Single(offset));
    }

    fn multi_draw_indexed_indirect(&mut self, base_offset: u64, count: u32) {
        self.events.push(CulledEvent::Multi(base_offset, count));
    }
}

impl CulledDrawTarget for TraceCulledTarget {
    fn set_visible_bind_group(&mut self, dynamic_offset: u32) {
        self.events.push(CulledEvent::Bind(dynamic_offset));
    }
}

#[test]
fn culled_draws_use_dynamic_offsets_only_without_indirect_first_instance() {
    let cull = MultiBatchCull {
        batch_count: 3,
        max_per_batch: CULL_SEGMENT_INSTANCES,
    };

    let single_batch = CulledDraws::from_capabilities(None, false, false);
    assert_eq!(single_batch.segment_binding_size(), None);
    let mut trace = TraceCulledTarget::default();
    single_batch.draw_calls(&mut trace);
    assert_eq!(trace.events, [CulledEvent::Bind(0), CulledEvent::Single(0)]);

    let with_first_instance = CulledDraws::from_capabilities(Some(cull), true, true);
    assert_eq!(with_first_instance.segment_binding_size(), None);
    let mut trace = TraceCulledTarget::default();
    with_first_instance.draw_calls(&mut trace);
    assert_eq!(trace.events, [CulledEvent::Bind(0), CulledEvent::Multi(0, 3)]);

    let without_first_instance = CulledDraws::from_capabilities(Some(cull), false, true);
    assert_eq!(
        without_first_instance.segment_binding_size(),
        Some(u64::from(CULL_SEGMENT_INSTANCES) * 4)
    );
    let mut trace = TraceCulledTarget::default();
    without_first_instance.draw_calls(&mut trace);
    assert_eq!(
        trace.events,
        [
            CulledEvent::Bind(0),
            CulledEvent::Single(0),
            CulledEvent::Bind(CULL_SEGMENT_INSTANCES * 4),
            CulledEvent::Single(INDIRECT_ARGS_STRIDE),
            CulledEvent::Bind(2 * CULL_SEGMENT_INSTANCES * 4),
            CulledEvent::Single(2 * INDIRECT_ARGS_STRIDE),
        ]
    );
}

#[test]
fn features_support_indirect_first_instance_checks_feature_flag() {
    use acacia_rhi::GraphicsFeatures;

    assert!(features_support_indirect_first_instance(
        GraphicsFeatures::INDIRECT_FIRST_INSTANCE
    ));
    assert!(!features_support_indirect_first_instance(GraphicsFeatures::empty()));
    assert!(!features_support_indirect_first_instance(
        GraphicsFeatures::MULTI_DRAW_INDIRECT
    ));
}

#[test]
fn set_config_resets_only_when_config_changes() {
    let mut buf = IndirectDrawBuffer::new();
    buf.push_batch(
        IndirectDrawBatch {
            args_index: 0,
            pipeline_key: 1,
            mesh_id: 2,
        },
        DrawIndexedIndirectArgs {
            index_count: 6,
            instance_count: 1,
            first_index: 0,
            base_vertex: 0,
            first_instance: 0,
        },
    );
    assert_eq!(buf.batch_count(), 1);

    buf.set_config(IndirectDrawConfig::default());
    assert_eq!(buf.batch_count(), 1);

    let next = IndirectDrawConfig {
        max_draws: 16,
        compact_draws: true,
    };
    buf.set_config(next);
    assert_eq!(buf.batch_count(), 0);
    assert_eq!(buf.config(), next);
}

#[test]
fn applied_settings_size_the_indirect_arguments() {
    let mut feature = AcaciaIndirectDrawFeature::new();
    let schema = std::sync::Arc::new(feature.settings_schema());
    let block = |settings: acacia_binary::Table| acacia_render::config::settings::settings_block(&schema, &settings);

    feature
        .apply_settings(&block(acacia_binary::Table::new()).unwrap())
        .unwrap();
    assert_eq!(feature.indirect_args_size(), 100_000 * 20);

    let settings = acacia_binary::Table::from([
        ("max_draws".to_owned(), acacia_binary::Value::Integer(8)),
        ("compact_draws".to_owned(), acacia_binary::Value::Boolean(false)),
    ]);
    feature.apply_settings(&block(settings).unwrap()).unwrap();
    assert_eq!(feature.indirect_args_size(), 8 * 20);

    let none = acacia_binary::Table::from([("max_draws".to_owned(), acacia_binary::Value::Integer(0))]);
    assert!(block(none).is_err());
}
