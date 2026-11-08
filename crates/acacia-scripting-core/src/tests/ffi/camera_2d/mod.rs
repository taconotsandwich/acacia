use super::*;
use crate::ffi::world_ptr::enter_world;
use crate::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
    overlay_get_camera_2d, take_commands,
};
use acacia_core::AssetId;
use acacia_ecs::world::World;

/// The renderer the live camera starts with, and the one scripts write.
const LIVE_RENDERER: [u8; 16] = [0x11; 16];
const SCRIPT_RENDERER: [u8; 16] = [0x22; 16];

fn asset(bytes: [u8; 16]) -> AssetId {
    AssetId::from_uuid(uuid::Uuid::from_bytes(bytes))
}

/// Layout-compatible stand-in for `acacia_render2d::Camera2D`. The FFI looks
/// the component up by the registered name "Camera2D" and reinterprets it as
/// `CameraLayout2D`, so the test crate (which cannot depend on
/// `acacia-render2d`) registers this identical-layout type under that name.
/// The layout is pinned by `CameraLayout2D` and the workspace layout
/// assertions; a mismatch here would scramble fields exactly as in prod.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, acacia_ecs::Component)]
struct TestCamera2D {
    zoom: f32,
    background_color: [f32; 4],
    viewport: [f32; 4],
    target_texture: u64,
    culling_mask: u32,
    zone_layers: u32,
    priority: i32,
    clear_mode: u8,
    renderer: AssetId,
}

/// Reset all thread-local dispatch state and build a world with a single
/// entity owning a "Camera2D" component with distinct, non-default fields.
fn setup() -> (World, FfiEntity) {
    exit_deferred();
    let _ = take_commands();
    end_script_overlay();

    let mut world = World::new();
    world.register_component::<TestCamera2D>("Camera2D");
    let entity = world.spawn();
    world.add_component(
        entity,
        TestCamera2D {
            zoom: 1.0,
            background_color: [0.1, 0.2, 0.3, 1.0],
            viewport: [0.0, 0.0, 1.0, 1.0],
            target_texture: 0,
            culling_mask: u32::MAX,
            zone_layers: u32::MAX,
            priority: 2,
            clear_mode: 1,
            renderer: asset(LIVE_RENDERER),
        },
    );
    (world, FfiEntity::from(entity))
}

fn camera(zoom: f32, priority: i32) -> FfiCamera2D {
    FfiCamera2D {
        zoom,
        background_color_r: 0.4,
        background_color_g: 0.5,
        background_color_b: 0.6,
        background_color_a: 1.0,
        viewport_x: 0.0,
        viewport_y: 0.0,
        viewport_width: 1.0,
        viewport_height: 1.0,
        target_texture: 0,
        culling_mask: u32::MAX,
        zone_layers: u32::MAX,
        priority,
        clear_mode: 1,
        renderer_id: SCRIPT_RENDERER,
    }
}

fn get_cam(entity: FfiEntity) -> FfiCamera2D {
    let mut out = FfiCamera2D {
        zoom: f32::NAN,
        background_color_r: f32::NAN,
        background_color_g: f32::NAN,
        background_color_b: f32::NAN,
        background_color_a: f32::NAN,
        viewport_x: f32::NAN,
        viewport_y: f32::NAN,
        viewport_width: f32::NAN,
        viewport_height: f32::NAN,
        target_texture: 0,
        culling_mask: 0,
        zone_layers: 0,
        priority: -1,
        clear_mode: 0,
        renderer_id: [0; 16],
    };
    let status = unsafe { acacia_camera2d_get(entity, &mut out) };
    assert_eq!(status, StatusCode::Ok);
    out
}

fn set_cam(entity: FfiEntity, cam: FfiCamera2D) -> StatusCode {
    unsafe { acacia_camera2d_set(entity, &cam) }
}

fn live_camera(world: &World, entity: FfiEntity) -> TestCamera2D {
    *world
        .get_component::<TestCamera2D>(acacia_core::Entity::from(entity))
        .unwrap()
}

#[test]
fn camera_2d_set_rejects_invalid_ffi_values() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        let mut cam = camera(1.0, 0);
        cam.zoom = 0.0;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.background_color_a = f32::NAN;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.viewport_width = 0.0;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.clear_mode = 4;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

/// Read-your-writes: in deferred mode, `acacia_camera2d_set` then
/// `acacia_camera2d_get` returns the freshly written value within the same
/// overlay scope, while the live world stays untouched.
#[test]
fn deferred_read_your_writes_camera_2d() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();

        assert_eq!(set_cam(entity, camera(3.5, 7)), StatusCode::Ok);
        let read = get_cam(entity);
        assert_eq!(read.zoom, 3.5, "must read its own write");
        assert_eq!(read.priority, 7, "must read its own write");
        assert_eq!(read.background_color_r, 0.4);
        assert_eq!(read.viewport_width, 1.0);
        assert_eq!(read.clear_mode, 1);

        // Live component is untouched (write was only deferred + overlaid).
        let live = scope.with_mut(|world| live_camera(world, entity));
        assert_eq!(live.zoom, 1.0, "live world must not be mutated");
        assert_eq!(live.priority, 2, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}

/// Cross-script snapshot: script A's pending camera write must NOT leak into
/// script B's overlay scope; B sees the start-of-phase snapshot.
#[test]
fn deferred_cross_script_camera_2d_sees_snapshot() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        enter_deferred();

        begin_script_overlay();
        assert_eq!(set_cam(entity, camera(9.0, 5)), StatusCode::Ok);
        assert_eq!(get_cam(entity).zoom, 9.0, "A sees its own write");
        end_script_overlay();

        begin_script_overlay();
        assert_eq!(
            get_cam(entity).zoom,
            1.0,
            "B must see the start-of-phase snapshot, not A's pending write"
        );
        assert_eq!(get_cam(entity).priority, 2, "B sees the live snapshot");
        end_script_overlay();

        exit_deferred();
        let _ = take_commands();
    })
    .expect("no world is bound");
}

/// Cross-phase visibility: a deferred camera write is NOT live during the
/// dispatch scope, but after `flush_core_commands` the live component
/// reflects it. The per-script overlay is also cleared once the scope ends,
/// so no pending write survives the flush.
#[test]
fn deferred_camera_2d_write_becomes_live_after_flush() {
    let (mut world, entity) = setup();
    let e = acacia_core::Entity::from(entity);
    enter_world(&mut world, |scope| {
        enter_deferred();

        // Dispatch scope: write is deferred + overlaid, not applied to the world.
        begin_script_overlay();
        assert_eq!(set_cam(entity, camera(4.25, 8)), StatusCode::Ok);
        end_script_overlay();

        // Overlay cleared at scope end; live component still at the old value.
        assert!(
            overlay_get_camera_2d(e).is_none(),
            "overlay must be cleared after the script scope"
        );
        scope.with_mut(|world| {
            assert_eq!(
                live_camera(world, entity).zoom,
                1.0,
                "live world must not be mutated before flush"
            );
        });

        // The world pointer must be released before flush takes &mut world.
    })
    .expect("no world is bound");
    exit_deferred();
    flush_core_commands(&mut world);

    let after = live_camera(&world, entity);
    assert_eq!(
        after.zoom, 4.25,
        "next phase must observe the flushed write"
    );
    assert_eq!(
        after.priority, 8,
        "next phase must observe the flushed write"
    );
    assert_eq!(
        after.background_color,
        [0.4, 0.5, 0.6, 1.0],
        "whole-component write replaces every field after flush"
    );
}

/// Non-deferred (editor) path is unchanged: set writes the live world
/// immediately and get reflects it without any overlay or buffered command.
#[test]
fn non_deferred_camera_2d_writes_are_immediate() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |scope| {
        // Deferred is OFF (editor path).

        assert_eq!(set_cam(entity, camera(2.5, 4)), StatusCode::Ok);
        assert_eq!(get_cam(entity).zoom, 2.5);

        let live = scope.with_mut(|world| live_camera(world, entity));
        assert_eq!(live.zoom, 2.5, "live world reflects write immediately");
        assert_eq!(live.priority, 4, "live world reflects write immediately");
        assert!(
            take_commands().is_empty(),
            "immediate path must not defer a command"
        );
    })
    .expect("no world is bound");
}

/// The renderer a camera names crosses the boundary as its asset id: a read
/// returns the live one, a deferred write is read back by its own script and
/// reaches the component at the flush.
#[test]
fn camera_2d_renderer_crosses_the_boundary() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        assert_eq!(get_cam(entity).renderer_id, LIVE_RENDERER);

        enter_deferred();
        begin_script_overlay();
        assert_eq!(set_cam(entity, camera(1.0, 0)), StatusCode::Ok);
        assert_eq!(get_cam(entity).renderer_id, SCRIPT_RENDERER);
        end_script_overlay();
    })
    .expect("no world is bound");
    exit_deferred();
    flush_core_commands(&mut world);
    assert_eq!(live_camera(&world, entity).renderer, asset(SCRIPT_RENDERER));
}

#[test]
fn camera_2d_zone_layers_reach_the_live_component_and_deferred_overlay() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |scope| {
        assert_eq!(get_cam(entity).zone_layers, u32::MAX);

        let mut camera = camera(1.0, 0);
        camera.zone_layers = 0b1010;
        assert_eq!(set_cam(entity, camera), StatusCode::Ok);
        scope.with_mut(|world| assert_eq!(live_camera(world, entity).zone_layers, 0b1010));

        enter_deferred();
        begin_script_overlay();
        camera.zone_layers = 0b0101;
        assert_eq!(set_cam(entity, camera), StatusCode::Ok);
        assert_eq!(get_cam(entity).zone_layers, 0b0101);
        scope.with_mut(|world| assert_eq!(live_camera(world, entity).zone_layers, 0b1010));
        end_script_overlay();
    })
    .expect("no world is bound");
    exit_deferred();
    flush_core_commands(&mut world);
    assert_eq!(live_camera(&world, entity).zone_layers, 0b0101);
}
