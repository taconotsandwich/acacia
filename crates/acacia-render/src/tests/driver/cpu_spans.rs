//! The CPU spans and the graph counter a frame records.

use std::sync::{Mutex, MutexGuard};

use acacia_profiler::scope::{self, ThreadFrameSamples};
use acacia_profiler::{CounterRecord, SpanRecord};

use super::pipeline_frame::assembled_mock_world;
use super::*;
use crate::frame_target::FrameTargetKind;

/// Recording is one switch for the whole process, so one test at a time sets it.
static RECORDING: Mutex<()> = Mutex::new(());

/// Holds the recording switch for one test, whose thread starts and ends
/// without samples.
pub(in crate::driver) struct ScopeRecording {
    _turn: MutexGuard<'static, ()>,
    previous: bool,
}

impl ScopeRecording {
    pub(in crate::driver) fn set(enabled: bool) -> Self {
        let turn = RECORDING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let previous = scope::is_enabled();
        scope::reset_thread_state();
        scope::set_enabled(enabled);
        Self { _turn: turn, previous }
    }
}

impl Drop for ScopeRecording {
    fn drop(&mut self) {
        scope::reset_thread_state();
        scope::set_enabled(self.previous);
    }
}

/// The spans as an indented tree, in the order they began. A span is recorded
/// when it ends, so its children come before it.
fn tree(spans: &[SpanRecord]) -> Vec<String> {
    let mut subtrees: Vec<(u32, Vec<String>)> = Vec::new();
    for span in spans {
        let children = subtrees
            .iter()
            .rposition(|(depth, _)| *depth <= span.depth)
            .map_or(0, |index| index + 1);
        let mut lines = vec![format!("{}{}", "  ".repeat(span.depth as usize), span.name)];
        lines.extend(subtrees.drain(children..).flat_map(|(_, lines)| lines));
        subtrees.push((span.depth, lines));
    }
    subtrees.into_iter().flat_map(|(_, lines)| lines).collect()
}

fn graphs(count: i64) -> Vec<CounterRecord> {
    vec![CounterRecord {
        name: "render.graphs".into(),
        value: count,
    }]
}

fn add_compute_pass(graph: &mut RhiRenderGraph) {
    graph.add_compute_pass("compute", |builder| {
        builder.set_side_effect();
        builder.set_compute_execute(|_, _| {});
    });
}

/// Adds a pass to the frame graph and none to an output's.
struct FramePass;

impl crate::feature::AcaciaRenderFeature for FramePass {
    fn id(&self) -> &'static str {
        "test::frame_pass"
    }

    fn name(&self) -> &str {
        "Frame pass"
    }

    fn add_frame_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, _world| add_compute_pass(graph));
    }

    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for FramePass {}

/// Writes a texture nothing reads, which no output's graph compiles with.
struct OrphanWriter;

impl crate::feature::AcaciaRenderFeature for OrphanWriter {
    fn id(&self) -> &'static str {
        "test::orphan_writer"
    }

    fn name(&self) -> &str {
        "Orphan writer"
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.add_pass("orphan", |builder| {
                builder.write_color("unread", acacia_rhi::TextureFormat::Rgba8Unorm);
            });
        });
    }
}

impl crate::engine::NativeRenderFeature for OrphanWriter {}

fn render_before_cameras(world: &mut World, frame: &mut RenderFrame<'_>) {
    frame.execute_graph(world, |graph, _| add_compute_pass(graph)).unwrap();
}

#[test]
fn a_frame_records_each_stage_and_counts_the_graphs_it_ran() {
    let (mut world, target) = assembled_mock_world(FrameTargetKind::Test);
    world.resource_mut::<AcaciaRenderer>().add_feature(Box::new(FramePass));
    world
        .resource_mut::<RenderOutputPreparers>()
        .register_before_cameras(render_before_cameras);
    let _recording = ScopeRecording::set(true);

    render_pipeline_system(&mut world);

    assert_eq!(target.render_failure(), None);
    let samples = scope::take_thread_samples();
    let camera = [
        "render.camera",
        "  render.output",
        "    render.output.setup",
        "    render.output.prepare",
        "    render.output.build_graph",
        "    render.output.warm",
        "    render.output.execute",
        "      render.graph.compile",
        "      render.graph.allocate",
        "      render.graph.record",
        "      render.graph.submit",
        "      render.graph.release",
        "    render.output.finish",
    ];
    let mut expected = vec![
        "render.prepare",
        "render.frame_passes",
        "  render.graph.compile",
        "  render.graph.allocate",
        "  render.graph.record",
        "  render.graph.submit",
        "  render.graph.release",
        "render.before_cameras",
        "  render.graph.compile",
        "  render.graph.allocate",
        "  render.graph.record",
        "  render.graph.submit",
        "  render.graph.release",
    ];
    expected.extend(camera.repeat(3));
    expected.push("render.screen_capture");
    assert_eq!(tree(&samples.spans), expected);
    assert_eq!(samples.dropped_spans, 0);
    assert_eq!(samples.counters, graphs(5));
}

#[test]
fn an_output_that_fails_ends_its_spans_where_it_stops() {
    let (mut world, target) = assembled_mock_world(FrameTargetKind::Test);
    let _recording = ScopeRecording::set(true);

    render_admitted_frame(
        &mut world,
        &target,
        &RenderTargetSettings::default(),
        |_| Ok(()),
        |world, frame, ()| {
            // No registry holds render textures, so this target does not resolve.
            let missing = RenderOutputDescriptor {
                target_texture: Some(7),
                ..Default::default()
            };
            assert!(!frame.render_output(world, missing));
            assert!(frame.render_output(world, RenderOutputDescriptor::default()));
        },
    );

    let samples = scope::take_thread_samples();
    assert_eq!(
        tree(&samples.spans),
        [
            "render.prepare",
            "render.frame_passes",
            "render.output",
            "  render.output.setup",
            "render.output",
            "  render.output.setup",
            "  render.output.prepare",
            "  render.output.build_graph",
            "  render.output.warm",
            "  render.output.execute",
            "    render.graph.compile",
            "    render.graph.allocate",
            "    render.graph.record",
            "    render.graph.submit",
            "    render.graph.release",
            "  render.output.finish",
            "render.screen_capture",
        ]
    );
    assert_eq!(samples.counters, graphs(1));
}

#[test]
fn a_graph_that_does_not_compile_stops_there_and_is_not_counted() {
    let (mut world, target) = assembled_mock_world(FrameTargetKind::Test);
    world
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(OrphanWriter));
    let _recording = ScopeRecording::set(true);

    render_admitted_frame(
        &mut world,
        &target,
        &RenderTargetSettings::default(),
        |_| Ok(()),
        |world, frame, ()| assert!(!frame.render_output(world, RenderOutputDescriptor::default())),
    );

    let samples = scope::take_thread_samples();
    assert_eq!(
        tree(&samples.spans),
        [
            "render.prepare",
            "render.frame_passes",
            "render.output",
            "  render.output.setup",
            "  render.output.prepare",
            "  render.output.build_graph",
            "  render.output.warm",
            "  render.output.execute",
            "    render.graph.compile",
            "  render.output.finish",
            "render.screen_capture",
        ]
    );
    assert_eq!(samples.counters, []);
}

#[test]
fn nothing_is_recorded_while_recording_is_off() {
    let (mut world, target) = assembled_mock_world(FrameTargetKind::Test);
    let _recording = ScopeRecording::set(false);

    render_pipeline_system(&mut world);

    assert_eq!(target.render_failure(), None);
    assert_eq!(scope::take_thread_samples(), ThreadFrameSamples::default());
}
