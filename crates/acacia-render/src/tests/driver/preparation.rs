use std::cell::Cell;
use std::sync::Mutex;

use super::*;

#[derive(Default)]
struct Order(Mutex<Vec<&'static str>>);
impl Resource for Order {}

fn record(world: &World, value: &'static str) {
    world.resource::<Order>().0.lock().unwrap().push(value);
}

struct BeginWitness;
impl crate::AcaciaRenderFeature for BeginWitness {
    fn id(&self) -> &'static str {
        "test::prepared_frame"
    }
    fn name(&self) -> &str {
        "Prepared frame witness"
    }
    fn add_frame_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |_graph, world| {
            record(world, "begin");
        });
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for BeginWitness {}

fn prepared_world() -> World {
    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(BeginWitness));
    world.insert_resource(pipeline);
    world.insert_resource(RhiRenderGraph::new(1, 1));
    world.insert_resource(Order::default());
    world
}

#[test]
fn no_target_and_missing_gpu_admission_never_prepare_or_render() {
    let mut world = prepared_world();
    let prepares = Cell::new(0);
    let renders = Cell::new(0);
    drive_render_pipeline(
        &mut world,
        |_| {
            prepares.set(prepares.get() + 1);
            Ok(())
        },
        |_, _, ()| renders.set(renders.get() + 1),
    );
    let target = frame_target();
    world.insert_resource(target.clone());
    drive_render_pipeline(
        &mut world,
        |_| {
            prepares.set(prepares.get() + 1);
            Ok(())
        },
        |_, _, ()| renders.set(renders.get() + 1),
    );
    assert_eq!((prepares.get(), renders.get()), (0, 0));
    let error = target.render_result().unwrap_err();
    assert!(matches!(error, crate::FrameTargetError::Render(_)));
    assert!(matches!(
        std::error::Error::source(&error).and_then(|source| source.downcast_ref::<RenderDriverError>()),
        Some(RenderDriverError::MissingResource("GpuDevice"))
    ));
    assert!(world.resource::<Order>().0.lock().unwrap().is_empty());
    assert!(world.get_resource::<RhiRenderGraph>().is_some());
}

#[test]
fn admitted_prepare_runs_once_before_begin_and_moves_the_same_owned_plan() {
    let mut world = prepared_world();
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let owned = Box::new(vec![3_u8, 7, 11]);
    let address = std::ptr::from_ref(owned.as_ref());
    render_admitted_frame(
        &mut world,
        &target,
        &settings,
        |world| {
            record(world, "prepare");
            Ok(owned)
        },
        |world, _, plan| {
            record(world, "render");
            assert_eq!(std::ptr::from_ref(plan.as_ref()), address);
            assert_eq!(*plan, [3, 7, 11]);
        },
    );
    assert_eq!(
        *world.resource::<Order>().0.lock().unwrap(),
        ["prepare", "begin", "render"]
    );
    assert!(world.get_resource::<RhiRenderGraph>().is_some());
}

#[test]
fn failed_prepare_records_failure_without_begin_render_or_stale_receivers() {
    #[derive(Debug)]
    struct FixturePrepareError;

    impl std::fmt::Display for FixturePrepareError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("fixture frame preparation failed")
        }
    }

    impl std::error::Error for FixturePrepareError {}

    let mut world = prepared_world();
    world.insert_resource(crate::FrameRenderViews::default());
    let target = frame_target();
    render_admitted_frame(
        &mut world,
        &target,
        &RenderTargetSettings::default(),
        |world| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            assert!(world.get_resource::<crate::FrameRenderViews>().is_none());
            record(world, "prepare");
            Err(Box::new(FixturePrepareError))
        },
        |world, _, ()| record(world, "render"),
    );
    assert_eq!(*world.resource::<Order>().0.lock().unwrap(), ["prepare"]);
    let error = target.render_result().unwrap_err();
    assert!(matches!(error, crate::FrameTargetError::Render(_)));
    assert!(
        std::error::Error::source(&error)
            .and_then(|source| source.downcast_ref::<FixturePrepareError>())
            .is_some()
    );
    assert!(world.get_resource::<RhiRenderGraph>().is_some());
    assert!(world.get_resource::<crate::FrameRenderViews>().is_none());
}

#[test]
fn unassembled_renderers_are_refused_with_a_typed_error() {
    let mut world = prepared_world();
    let target = frame_target();
    world.insert_resource(target.clone());
    let crate::timestamp_test_support::Fixture { gpu, raw: _raw } =
        crate::timestamp_test_support::Fixture::with_resources();
    world.insert_resource(gpu);

    let prepares = Cell::new(0);
    let renders = Cell::new(0);
    drive_render_pipeline(
        &mut world,
        |_| {
            prepares.set(prepares.get() + 1);
            Ok(())
        },
        |_, _, ()| renders.set(renders.get() + 1),
    );
    assert_eq!((prepares.get(), renders.get()), (0, 0));
    let error = target.render_result().unwrap_err();
    assert!(matches!(
        std::error::Error::source(&error).and_then(|source| source.downcast_ref::<RenderDriverError>()),
        Some(RenderDriverError::RenderersNotAssembled)
    ));
}
