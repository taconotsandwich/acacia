//! `Application` over the host's `AppExit` and `FrameDemand` resources.

use alloc::sync::Arc;

use acacia_app::{AppExit, FrameDemand, FrameRenderMode, FrameUpdateMode};
use acacia_ecs::{World, WorldAccess};
use acacia_scripting_core::StatusCode;

use crate::access::{EventAccessRegistry, ResourceAccessRegistry};
use crate::ctx::{Application, ScriptCtx, ScriptSeams};

/// Seams exposing the two resources `Application` reads, as the runtime's
/// allowlist does.
fn seams() -> ScriptSeams {
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<AppExit>();
    resources.register::<FrameDemand>();
    ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()))
}

#[test]
fn quit_requests_the_exit_code_and_ends_play() {
    let mut world = World::new();
    let exit = AppExit::default();
    world.insert_resource(exit.clone());
    let entity = world.spawn();
    let seams = seams();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert!(Application::is_playing(&ctx));
    assert_eq!(Application::quit(&ctx, 7), Ok(()));
    assert_eq!(exit.exit_code(), Some(7));
    assert!(!Application::is_playing(&ctx));
}

#[test]
fn a_host_without_an_exit_resource_plays_on_and_refuses_a_quit() {
    let mut world = World::new();
    let entity = world.spawn();
    let seams = seams();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert!(Application::is_playing(&ctx));
    assert_eq!(Application::quit(&ctx, 0), Err(StatusCode::NotReady));
}

#[test]
fn frame_modes_read_and_write_the_hosts_frame_demand() {
    let mut world = World::new();
    world.insert_resource(FrameDemand::new(
        FrameUpdateMode::Continuous,
        FrameRenderMode::Continuous,
    ));
    let entity = world.spawn();
    let seams = seams();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(Application::update_mode(&ctx), Some(FrameUpdateMode::Continuous));
    assert_eq!(Application::render_mode(&ctx), Some(FrameRenderMode::Continuous));
    assert_eq!(Application::set_update_mode(&ctx, FrameUpdateMode::OnDemand), Ok(()));
    assert_eq!(Application::set_render_mode(&ctx, FrameRenderMode::OnDemand), Ok(()));
    assert_eq!(Application::update_mode(&ctx), Some(FrameUpdateMode::OnDemand));
    assert_eq!(Application::render_mode(&ctx), Some(FrameRenderMode::OnDemand));
}

#[test]
fn frame_requests_mark_the_hosts_frame_demand() {
    let mut world = World::new();
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    world.insert_resource(demand.clone());
    let entity = world.spawn();
    let seams = seams();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    let _ = demand.take_work();

    assert_eq!(Application::request_update(&ctx), Ok(()));
    assert!(demand.has_update_work());
    assert!(!demand.has_render_work());
    let _ = demand.take_work();

    assert_eq!(Application::request_render(&ctx), Ok(()));
    assert!(!demand.has_update_work());
    assert!(demand.has_render_work());
    let _ = demand.take_work();

    assert_eq!(Application::request_frame(&ctx), Ok(()));
    assert!(demand.has_update_work());
    assert!(demand.has_render_work());
}

#[test]
fn a_host_without_frame_demand_has_no_modes_and_refuses_requests() {
    let mut world = World::new();
    let entity = world.spawn();
    let seams = seams();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(Application::update_mode(&ctx), None);
    assert_eq!(Application::render_mode(&ctx), None);
    assert_eq!(
        Application::set_update_mode(&ctx, FrameUpdateMode::OnDemand),
        Err(StatusCode::NotReady)
    );
    assert_eq!(
        Application::set_render_mode(&ctx, FrameRenderMode::OnDemand),
        Err(StatusCode::NotReady)
    );
    assert_eq!(Application::request_update(&ctx), Err(StatusCode::NotReady));
    assert_eq!(Application::request_render(&ctx), Err(StatusCode::NotReady));
    assert_eq!(Application::request_frame(&ctx), Err(StatusCode::NotReady));
}
