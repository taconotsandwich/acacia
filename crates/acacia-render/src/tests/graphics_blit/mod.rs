use acacia_app::App;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureRef};
use acacia_ecs::{IntoSystemConfig, Phase, ResMut, Resource, World, resource_changed};
use acacia_gpu::{RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, TextureFormat};
use acacia_rhi::Handle;

use super::*;
use crate::RenderCorePlugin;

#[test]
fn graphics_blit_runs_before_compute_dispatch_in_pre_render() {
    #[derive(Default)]
    struct Order {
        events: Vec<&'static str>,
    }
    impl Resource for Order {}

    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    app.add_resource(Order::default());
    app.add_resource(RuntimeRenderTextureRegistry::new());
    let dest = app
        .world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let src = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(dest.value()));
    app.world.resource_mut::<GraphicsBlitQueue>().enqueue(src, dest);

    app.schedule
        .add_exclusive_system_to_set(Phase::PreRender, "ComputeDispatch", |world: &mut World| {
            let remaining = world.resource::<GraphicsBlitQueue>().len();
            let entry = if remaining == 0 {
                "compute_after_drained_blit"
            } else {
                "compute_saw_undrained_blit"
            };
            world.resource_mut::<Order>().events.push(entry);
        });

    app.update();
    assert_eq!(app.world.resource::<Order>().events, vec!["compute_after_drained_blit"]);
}

#[test]
fn idle_frame_does_not_mark_graphics_blit_queue_changed() {
    #[derive(Default)]
    struct ChangeCount(u32);
    impl Resource for ChangeCount {}

    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    app.add_resource(ChangeCount::default());
    app.schedule.add_system_config(
        Phase::PostRender,
        (|mut count: ResMut<'_, ChangeCount>| {
            count.0 += 1;
        })
        .run_if(resource_changed::<GraphicsBlitQueue>()),
    );
    app.update();
    assert_eq!(app.world.resource::<ChangeCount>().0, 1);

    app.update();
    assert_eq!(
        app.world.resource::<ChangeCount>().0,
        1,
        "idle frame must not mark GraphicsBlitQueue changed"
    );
}

#[test]
fn queued_blit_failure_logs_once_per_source_and_reason_without_panicking() {
    let mut world = World::new();
    world.insert_resource(RuntimeRenderTextureRegistry::new());
    world.insert_resource(GraphicsBlitQueue::new());
    let dest = world
        .resource_mut::<RuntimeRenderTextureRegistry>()
        .create(4, 4, TextureFormat::Rgba8UnormSrgb)
        .unwrap();
    let stale_src = texture_ref_from_parts(TextureRefParts::RuntimeTexture(0x1_0000_0001));
    let other_src = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));

    let logs = crate::test_logs::logged(tracing::Level::WARN, || {
        world.resource_mut::<GraphicsBlitQueue>().enqueue(stale_src, dest);
        world.resource_mut::<GraphicsBlitQueue>().enqueue(stale_src, dest);
        world.resource_mut::<GraphicsBlitQueue>().enqueue(other_src, dest);
        execute_graphics_blits_system(&mut world);
    });

    let blit_warns: Vec<_> = logs
        .iter()
        .filter(|msg| msg.contains("queued graphics blit from"))
        .collect();
    assert_eq!(
        blit_warns.len(),
        2,
        "expected one warning per distinct (source, reason), got: {blit_warns:?}"
    );
}

#[test]
fn blit_refuses_nil_same_target_and_stale_destination() {
    let mut world = World::new();
    let mut targets = RuntimeRenderTextureRegistry::new();
    let dest = targets.create(4, 4, TextureFormat::Rgba8UnormSrgb).unwrap();
    world.insert_resource(targets);

    assert_eq!(
        blit_texture_to_runtime_render_texture(&mut world, TextureRef::nil(), dest),
        Err(GraphicsError::NilBlitSource)
    );
    assert_eq!(
        blit_texture_to_runtime_render_texture(
            &mut world,
            texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(dest.value())),
            dest,
        ),
        Err(GraphicsError::SameBlitTarget)
    );
    assert_eq!(
        blit_texture_to_runtime_render_texture(
            &mut world,
            texture_ref_from_parts(TextureRefParts::RuntimeTexture(0x1_0000_0001)),
            Handle::<RuntimeRenderTextureEntry>::PLACEHOLDER,
        ),
        Err(GraphicsError::StaleBlitDestination)
    );
}
