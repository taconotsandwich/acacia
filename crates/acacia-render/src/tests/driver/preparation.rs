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
impl crate::RenderFeature for BeginWitness {
    fn id(&self) -> &'static str {
        "test::prepared_frame"
    }
    fn name(&self) -> &str {
        "Prepared frame witness"
    }
    fn build_frame(&self, _graph: &mut RenderGraph, world: &World) {
        record(world, "begin");
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

fn prepared_world() -> World {
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(BeginWitness));
    world.insert_resource(pipeline);
    world.insert_resource(RenderGraph::new(1, 1));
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
    assert_eq!(error.to_string(), "rendering requires GpuDevice");
    assert!(std::error::Error::source(&error).is_some());
    assert!(world.resource::<Order>().0.lock().unwrap().is_empty());
    assert!(world.get_resource::<RenderGraph>().is_some());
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
    assert!(world.get_resource::<RenderGraph>().is_some());
}

#[test]
fn failed_prepare_records_failure_without_begin_render_or_stale_receivers() {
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
            Err("fixture frame preparation failed".into())
        },
        |world, _, ()| record(world, "render"),
    );
    assert_eq!(*world.resource::<Order>().0.lock().unwrap(), ["prepare"]);
    let error = target.render_result().unwrap_err();
    assert!(matches!(error, crate::FrameTargetError::Render(_)));
    assert_eq!(error.to_string(), "fixture frame preparation failed");
    assert!(std::error::Error::source(&error).is_some());
    assert!(world.get_resource::<RenderGraph>().is_some());
    assert!(world.get_resource::<crate::FrameRenderViews>().is_none());
}
