use std::sync::Mutex;

use super::*;
use acacia_ecs::{GlobalTransform2D, GlobalTransform3D};
use acacia_loader::Handle;
use acacia_zone::{
    Zone2D, Zone3D, ZoneOverride, ZoneOverrideRegistry, ZoneProfile, ZoneShape2D, ZoneShape3D, ZoneType, ZoneValue,
};
use glam::{Vec2, Vec3};

#[derive(Clone, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "render.tests.Look", resolve_mode = Ordered)]
struct Look {
    #[zone_field(blend = Lerp)]
    amount: ZoneValue<f32>,
}

#[derive(Default)]
struct Observed {
    prepared: Vec<f32>,
    built: Mutex<Vec<f32>>,
    frame_had_zones: Mutex<Vec<bool>>,
}

impl Resource for Observed {}

fn amount(world: &World) -> f32 {
    let base = Look::default();
    world
        .get_resource::<crate::CurrentRenderZones>()
        .map(|zones| zones.evaluate(world, base.clone()))
        .unwrap_or(base)
        .amount
        .value
}

fn prepare(world: &mut World) {
    let amount = amount(world);
    world.resource_mut::<Observed>().prepared.push(amount);
}

struct ZoneFeature;

impl crate::RenderFeature for ZoneFeature {
    fn id(&self) -> &'static str {
        "zone_test"
    }

    fn name(&self) -> &str {
        "Zone test"
    }

    fn build_frame(&self, _graph: &mut RenderGraph, world: &World) {
        world
            .resource::<Observed>()
            .frame_had_zones
            .lock()
            .unwrap()
            .push(world.get_resource::<crate::CurrentRenderZones>().is_some());
    }

    fn build(&self, _graph: &mut RenderGraph, world: &World) {
        world.resource::<Observed>().built.lock().unwrap().push(amount(world));
    }
}

fn profile(world: &World, amount: f32) -> Handle<ZoneProfile> {
    let handle = Handle::new(AssetId::new());
    assert!(handle.set_loading());
    assert!(
        handle.set_loaded(
            ZoneProfile::new()
                .with(
                    &binding(world),
                    Look {
                        amount: ZoneValue::set(amount),
                    }
                )
                .unwrap()
        )
    );
    handle
}

#[test]
fn each_camera_evaluates_its_own_zones_before_preparation_and_building() {
    let mut world = World::new();
    acacia_zone::Zones::install(&mut world);
    let batch = world
        .resource::<ZoneOverrideRegistry>()
        .begin_registration("render-tests")
        .unwrap();
    batch.register::<Look>().unwrap();
    batch.commit().unwrap();
    let local = world.spawn();
    world.add_component(
        local,
        Zone3D {
            shape: ZoneShape3D::Box,
            box_size: Vec3::splat(2.0),
            layers: 1,
            profile: profile(&world, 10.0),
            ..Default::default()
        },
    );
    world.add_component(local, GlobalTransform3D::identity());
    let local = world.spawn();
    world.add_component(
        local,
        Zone2D {
            shape: ZoneShape2D::Circle,
            circle_radius: 1.0,
            layers: 2,
            profile: profile(&world, 20.0),
            ..Default::default()
        },
    );
    world.add_component(local, GlobalTransform2D::default());
    let global = world.spawn();
    world.add_component(
        global,
        Zone3D {
            layers: 4,
            profile: profile(&world, 30.0),
            ..Default::default()
        },
    );

    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(ZoneFeature));
    world.insert_resource(pipeline);
    world.insert_resource(Observed::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], prepare);
    world.insert_resource(preparers);
    let mut graph = RenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderPipelineFrame::begin(&mut world, &mut graph, &target, &settings);
    use crate::ZonePoint::{Point2D, Point3D};
    let outputs = [
        (Some(Point3D(Vec3::ZERO)), 1),
        (Some(Point3D(Vec3::splat(10.0))), 1),
        (Some(Point2D(Vec2::ZERO)), 2),
        (Some(Point3D(Vec3::ZERO)), 2),
        (Some(Point2D(Vec2::ZERO)), 1),
        (None, u32::MAX),
        (Some(Point3D(Vec3::ZERO)), 4),
    ];
    for (zone_point, zone_layers) in outputs {
        frame.render_output(
            &mut world,
            RenderOutputDescriptor {
                zone_point,
                zone_layers,
                ..Default::default()
            },
        );
    }
    let expected = [10.0, 0.0, 20.0, 0.0, 0.0, 0.0, 30.0];
    assert_eq!(
        world.resource::<Observed>().prepared,
        expected,
        "zone overrides are ready before each output preparer"
    );
    assert_eq!(*world.resource::<Observed>().built.lock().unwrap(), expected);

    let _next = RenderPipelineFrame::begin(&mut world, &mut graph, &target, &settings);
    assert_eq!(
        *world.resource::<Observed>().frame_had_zones.lock().unwrap(),
        [false, false],
        "frame work does not inherit the last camera's zones"
    );
    assert!(world.get_resource::<crate::CurrentRenderZones>().is_none());
}

fn binding(world: &World) -> ZoneType<Look> {
    world
        .resource::<ZoneOverrideRegistry>()
        .bind(&Look::schema().type_name)
        .unwrap()
        .try_into()
        .unwrap()
}
