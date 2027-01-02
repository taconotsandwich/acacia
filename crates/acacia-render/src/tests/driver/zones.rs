use acacia_core::{SettingOverride, Vector3};
use acacia_zone::engine::ZoneProfileHandle;
use std::sync::Mutex;

use super::*;
use acacia_ecs::{WorldTransform2D, WorldTransform3D};
use acacia_loader::Handle;
use acacia_zone::engine::insert_zone_override;
use acacia_zone::{
    Zone2D, Zone3D, ZoneOverride, ZoneOverrideRegistry, ZoneProfile, ZoneShape2D, ZoneShape3D, ZoneType,
};
use glam::{Vec2, Vec3};

#[derive(Clone, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "render.tests.Look", resolve_mode = Ordered)]
struct Look {
    #[zone_field(blend = Lerp)]
    amount: SettingOverride<f32>,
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
    crate::CurrentRenderZones::current(world)
        .map(|zones| zones.evaluate(&binding(world), base.clone(), None).unwrap())
        .unwrap_or(base)
        .amount
        .value
}

fn prepare(world: &mut World) {
    let amount = amount(world);
    world.resource_mut::<Observed>().prepared.push(amount);
}

struct ZoneFeature;

impl crate::AcaciaRenderFeature for ZoneFeature {
    fn id(&self) -> &'static str {
        "zone_test"
    }

    fn name(&self) -> &str {
        "Zone test"
    }

    fn add_frame_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |_graph, world| {
            world
                .resource::<Observed>()
                .frame_had_zones
                .lock()
                .unwrap()
                .push(world.get_resource::<crate::CurrentRenderZones>().is_some());
        });
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |_graph, world| {
            world.resource::<Observed>().built.lock().unwrap().push(amount(world));
        });
    }
}

impl crate::engine::NativeRenderFeature for ZoneFeature {}

fn profile(world: &World, amount: f32) -> Handle<ZoneProfile> {
    let mut authored = ZoneProfile::default();
    insert_zone_override(
        &mut authored,
        &binding(world),
        Look {
            amount: SettingOverride::set(amount),
        },
    )
    .unwrap();
    let handle = Handle::new(AssetId::new());
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, authored));
    handle
}

#[test]
fn each_camera_evaluates_its_own_zones_before_preparation_and_building() {
    let mut world = World::new();
    acacia_zone::engine::install_zones(&mut world);
    let batch = acacia_zone::engine::begin_zone_registration(&world.resource::<ZoneOverrideRegistry>(), "render-tests")
        .unwrap();
    batch.register::<Look>().unwrap();
    batch.commit().unwrap();
    let local = world.spawn();
    world.add_component(
        local,
        Zone3D::default()
            .with_shape(ZoneShape3D::cuboid(Vector3::splat(2.0)))
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(1))
            .with_profile_handle(profile(&world, 10.0)),
    );
    world.add_component(local, WorldTransform3D::identity());
    let local = world.spawn();
    world.add_component(
        local,
        Zone2D::default()
            .with_shape(ZoneShape2D::circle(1.0))
            .unwrap()
            .with_layers(acacia_zone::ZoneLayerMask::new(2))
            .with_profile_handle(profile(&world, 20.0)),
    );
    world.add_component(local, WorldTransform2D::default());
    let global = world.spawn();
    world.add_component(
        global,
        Zone3D::default()
            .with_layers(acacia_zone::ZoneLayerMask::new(4))
            .with_profile_handle(profile(&world, 30.0)),
    );

    acacia_zone::engine::prepare_zones(&mut world);
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(ZoneFeature));
    world.insert_resource(pipeline);
    world.insert_resource(Observed::default());
    let mut preparers = RenderOutputPreparers::default();
    preparers.register(&[], prepare);
    world.insert_resource(preparers);
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings::default();
    let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
    let outputs = [
        Some(acacia_zone::ZoneQuery::Query3D(
            acacia_zone::engine::query_zones_3d(&world, Vec3::ZERO, acacia_zone::ZoneLayerMask::new(1)).unwrap(),
        )),
        Some(acacia_zone::ZoneQuery::Query3D(
            acacia_zone::engine::query_zones_3d(&world, Vec3::splat(10.0), acacia_zone::ZoneLayerMask::new(1)).unwrap(),
        )),
        Some(acacia_zone::ZoneQuery::Query2D(
            acacia_zone::engine::query_zones_2d(&world, Vec2::ZERO, acacia_zone::ZoneLayerMask::new(2)).unwrap(),
        )),
        Some(acacia_zone::ZoneQuery::Query3D(
            acacia_zone::engine::query_zones_3d(&world, Vec3::ZERO, acacia_zone::ZoneLayerMask::new(2)).unwrap(),
        )),
        Some(acacia_zone::ZoneQuery::Query2D(
            acacia_zone::engine::query_zones_2d(&world, Vec2::ZERO, acacia_zone::ZoneLayerMask::new(1)).unwrap(),
        )),
        None,
        Some(acacia_zone::ZoneQuery::Query3D(
            acacia_zone::engine::query_zones_3d(&world, Vec3::ZERO, acacia_zone::ZoneLayerMask::new(4)).unwrap(),
        )),
    ];
    for zone_query in outputs {
        frame.render_output(
            &mut world,
            RenderOutputDescriptor {
                zone_query,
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

    let _next = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
    assert_eq!(
        *world.resource::<Observed>().frame_had_zones.lock().unwrap(),
        [false, false],
        "frame work does not inherit the last camera's zones"
    );
    assert!(world.get_resource::<crate::CurrentRenderZones>().is_none());
}

fn binding(world: &World) -> ZoneType<Look> {
    acacia_zone::engine::bind_zone_type(&world.resource::<ZoneOverrideRegistry>(), &Look::schema().type_name)
        .unwrap()
        .try_into()
        .unwrap()
}
