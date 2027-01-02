//! `Application` over the host's `AppExit`, `FrameDemand` and
//! `PlayerSettings` resources.

use alloc::sync::Arc;

use crate::ctx::ApplicationError;
use acacia_app::{AppExit, FrameDemand, FrameRenderMode, FrameUpdateMode, PlayerSettings};
use acacia_ecs::{World, WorldAccess};

use crate::access::{EventAccessRegistry, ResourceAccessRegistry};
use crate::ctx::{Application, ApplicationSeam, OpenUrlError, ScriptCtx, ScriptSeams};

/// Seams exposing the resources `Application` reaches, as the runtime's
/// allowlist does.
fn seams() -> ScriptSeams {
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<AppExit>();
    resources.register::<FrameDemand>();
    resources.register::<PlayerSettings>();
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
    assert_eq!(Application::quit(&ctx, 0), Err(ApplicationError::Unavailable));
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
        Err(ApplicationError::Unavailable)
    );
    assert_eq!(
        Application::set_render_mode(&ctx, FrameRenderMode::OnDemand),
        Err(ApplicationError::Unavailable)
    );
    assert_eq!(Application::request_update(&ctx), Err(ApplicationError::Unavailable));
    assert_eq!(Application::request_render(&ctx), Err(ApplicationError::Unavailable));
    assert_eq!(Application::request_frame(&ctx), Err(ApplicationError::Unavailable));
}

#[test]
fn the_frame_rate_cap_reads_and_writes_the_player_settings() {
    let mut world = World::new();
    world.insert_resource(PlayerSettings::default());
    let entity = world.spawn();
    let seams = seams();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_world(&mut world), &seams);

    assert_eq!(Application::target_frame_rate(&ctx), Some(-1));
    assert_eq!(Application::set_target_frame_rate(&mut ctx, 30), Ok(()));
    assert_eq!(Application::target_frame_rate(&ctx), Some(30));
    assert_eq!(Application::set_target_frame_rate(&mut ctx, 0), Ok(()));
    assert_eq!(Application::target_frame_rate(&ctx), Some(0));
    drop(ctx);
    assert_eq!(world.resource::<PlayerSettings>().target_frame_rate, 0);
}

#[test]
fn a_host_without_player_settings_has_no_cap_and_refuses_one() {
    let mut world = World::new();
    let entity = world.spawn();
    let seams = seams();
    let mut ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_world(&mut world), &seams);

    assert_eq!(Application::target_frame_rate(&ctx), None);
    assert_eq!(
        Application::set_target_frame_rate(&mut ctx, 60),
        Err(ApplicationError::Unavailable)
    );
}

#[test]
fn native_payload_directories_and_open_url_route_through_application_seam() {
    let mut world = World::new();
    let entity = world.spawn();

    let unavailable = seams().with_application(ApplicationSeam::unavailable());
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &unavailable);
    assert_eq!(Application::native_library_directory(&ctx), "");
    assert_eq!(Application::native_resource_directory(&ctx), "");
    assert_eq!(
        Application::open_url(&ctx, "https://example.com"),
        Err(OpenUrlError::Unavailable)
    );

    let custom = seams().with_application(ApplicationSeam::from_fns(
        |out| {
            out.clear();
            out.push_str("/app/Frameworks");
        },
        |out| {
            out.clear();
            out.push_str("/app/Resources");
        },
        |url, detail| {
            detail.clear();
            match url {
                "https://example.com" => 0,
                "relative/path" => 1,
                "unsupported://app" => 2,
                _ => {
                    detail.push_str("opener failed");
                    4
                }
            }
        },
    ));
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &custom);
    assert_eq!(Application::native_library_directory(&ctx), "/app/Frameworks");
    assert_eq!(Application::native_resource_directory(&ctx), "/app/Resources");
    assert_eq!(Application::open_url(&ctx, "https://example.com"), Ok(()));
    assert_eq!(
        Application::open_url(&ctx, "relative/path"),
        Err(OpenUrlError::InvalidUrl)
    );
    assert_eq!(
        Application::open_url(&ctx, "unsupported://app"),
        Err(OpenUrlError::UnsupportedPlatform)
    );
    assert_eq!(
        Application::open_url(&ctx, "mailto:fail@example.com"),
        Err(OpenUrlError::SpawnProcess(alloc::string::String::from("opener failed")))
    );
}
