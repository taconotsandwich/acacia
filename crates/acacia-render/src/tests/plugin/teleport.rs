use super::*;
use acacia_ecs::{GlobalTransform3D, LocalTransform3D, TransformTeleportError};

struct TeleportProbe {
    parent: acacia_ecs::Entity,
    child: acacia_ecs::Entity,
    observed: Vec<Option<glam::Mat4>>,
    late_attempted: bool,
}

impl acacia_ecs::Resource for TeleportProbe {}

fn local_at(x: f32) -> LocalTransform3D {
    LocalTransform3D {
        position: glam::Vec3::new(x, 0.0, 0.0),
        ..Default::default()
    }
}

fn fixture(child_offset: f32) -> App {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    app.world
        .register_component::<LocalTransform3D>("LocalTransform3D");
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");
    app.world.register_component::<acacia_ecs::Parent>("Parent");
    app.world
        .register_component::<acacia_ecs::Children>("Children");
    let parent = app.world.spawn();
    app.world.add_component(parent, local_at(0.0));
    let child = app.world.spawn();
    app.world.add_component(child, local_at(child_offset));
    app.world.set_parent(child, parent);
    app.world.propagate_transforms_3d();
    app.add_resource(TeleportProbe {
        parent,
        child,
        observed: Vec::new(),
        late_attempted: false,
    });
    app
}

fn observe_teleport(world: &mut acacia_ecs::World) {
    // Like the real collection owner, prepare at first use. Repeated
    // consumers must not republish or drain the shared snapshot.
    world.begin_transform_motion_frame();
    let child = world.resource::<TeleportProbe>().child;
    let reset = world
        .resource::<acacia_ecs::TransformMotionResets>()
        .get(child);
    world.resource_mut::<TeleportProbe>().observed.push(reset);
}

fn first_teleport_reader(world: &mut acacia_ecs::World) {
    observe_teleport(world);
    let (parent, attempted) = {
        let probe = world.resource::<TeleportProbe>();
        (probe.parent, probe.late_attempted)
    };
    if !attempted {
        world.resource_mut::<TeleportProbe>().late_attempted = true;
        let local_before = *world.get_component::<LocalTransform3D>(parent).unwrap();
        let global_before = *world.get_component::<GlobalTransform3D>(parent).unwrap();
        assert_eq!(
            world.teleport_transform_3d(parent, local_at(20.0)),
            Err(TransformTeleportError::RenderSnapshotInUse),
        );
        assert_eq!(
            *world.get_component::<LocalTransform3D>(parent).unwrap(),
            local_before
        );
        assert_eq!(
            *world.get_component::<GlobalTransform3D>(parent).unwrap(),
            global_before
        );
        // A refused teleport must not leave a late pose queue that can
        // overwrite an ordinary relative write.
        world
            .get_component_mut::<LocalTransform3D>(parent)
            .unwrap()
            .position
            .x += 1.0;
    }
}

#[test]
fn teleport_requests_are_shared_until_the_render_frame_ends() {
    use acacia_app::FrameExecution;

    let mut app = fixture(2.0);
    let parent = app.world.resource::<TeleportProbe>().parent;
    app.world
        .teleport_transform_3d(parent, local_at(10.0))
        .unwrap();
    app.add_exclusive_system(Phase::Render, first_teleport_reader);
    app.add_exclusive_system(Phase::Render, observe_teleport);
    app.run_frame(FrameExecution::UpdateOnly);
    app.schedule.end_unrendered_frame(&mut app.world);
    app.run_frame(FrameExecution::RenderOnly);
    assert_eq!(
        app.world.resource::<TeleportProbe>().observed,
        vec![
            Some(glam::Mat4::from_translation(glam::Vec3::new(
                12.0, 0.0, 0.0
            )));
            2
        ],
        "all consumers must see the same descendant destination",
    );
    assert_eq!(
        app.world
            .get_component::<LocalTransform3D>(parent)
            .unwrap()
            .position
            .x,
        11.0
    );
    app.world.resource_mut::<TeleportProbe>().observed.clear();
    app.world
        .teleport_transform_3d(parent, local_at(20.0))
        .unwrap();
    app.run_frame(FrameExecution::RenderOnly);
    assert_eq!(
        app.world.resource::<TeleportProbe>().observed,
        vec![
            Some(glam::Mat4::from_translation(glam::Vec3::new(
                22.0, 0.0, 0.0
            )));
            2
        ],
        "a refused late teleport can be retried after frame-end retirement",
    );
    app.world.resource_mut::<TeleportProbe>().observed.clear();
    app.run_frame(FrameExecution::RenderOnly);
    assert_eq!(
        app.world.resource::<TeleportProbe>().observed,
        vec![None; 2]
    );
}

fn late_pre_render_teleport(world: &mut acacia_ecs::World) {
    let parent = world.resource::<TeleportProbe>().parent;
    world.teleport_transform_3d(parent, local_at(10.0)).unwrap();
}

#[test]
fn a_late_pre_render_teleport_reaches_this_frames_history_consumers() {
    let mut app = fixture(0.0);
    let child = app.world.resource::<TeleportProbe>().child;
    app.add_exclusive_system(Phase::PreRender, late_pre_render_teleport);
    app.add_exclusive_system(Phase::Render, observe_teleport);
    app.add_exclusive_system(Phase::Render, observe_teleport);
    app.run_frame(acacia_app::FrameExecution::RenderOnly);
    assert_eq!(
        app.world
            .get_component::<GlobalTransform3D>(child)
            .unwrap()
            .position
            .x,
        10.0
    );
    assert_eq!(
        app.world.resource::<TeleportProbe>().observed,
        vec![
            Some(glam::Mat4::from_translation(glam::Vec3::new(
                10.0, 0.0, 0.0
            )));
            2
        ],
        "the pose rendered after late PreRender must have this frame's shared teleport baseline",
    );
}

#[test]
fn equal_and_repeated_teleports_keep_the_last_destination_and_later_motion() {
    let mut app = fixture(2.0);
    let parent = app.world.resource::<TeleportProbe>().parent;
    let child = app.world.resource::<TeleportProbe>().child;
    app.world
        .teleport_transform_3d(parent, local_at(10.0))
        .unwrap();
    app.world
        .teleport_transform_3d(parent, local_at(10.0))
        .unwrap();
    app.world
        .teleport_transform_3d(parent, local_at(20.0))
        .unwrap();
    app.world
        .get_component_mut::<LocalTransform3D>(parent)
        .unwrap()
        .position
        .x += 1.0;
    app.world.propagate_transforms_3d();
    app.world.begin_transform_motion_frame();
    app.world.begin_transform_motion_frame();
    assert_eq!(
        app.world
            .resource::<acacia_ecs::TransformMotionResets>()
            .get(child)
            .unwrap()
            .w_axis
            .x,
        22.0
    );
    assert_eq!(
        app.world
            .get_component::<GlobalTransform3D>(child)
            .unwrap()
            .position
            .x,
        23.0
    );
    app.world.end_transform_motion_frame();
    app.world
        .teleport_transform_3d(parent, local_at(30.0))
        .unwrap();
    app.world.despawn(child);
    let replacement = app.world.spawn();
    app.world.add_component(replacement, local_at(1.0));
    app.world.begin_transform_motion_frame();
    assert_ne!(replacement, child);
    assert!(
        app.world
            .resource::<acacia_ecs::TransformMotionResets>()
            .get(replacement)
            .is_none()
    );
}
