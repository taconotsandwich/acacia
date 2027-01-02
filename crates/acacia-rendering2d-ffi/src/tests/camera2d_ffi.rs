use super::*;
use crate::overlays::overlay_get_camera_2d;
use acacia_app::RenderLayerMask;
use acacia_core::engine::EntityBits;
use acacia_core::{AssetId, Vector2Int};
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred};
use acacia_scripting_core::types::{FfiTextureRef, FfiVec2};
use acacia_scripting_ffi::domain_commands::{flush_domain_commands, take_domain_commands};

/// The renderer the live camera starts with, and the one scripts write.
const LIVE_RENDERER: [u8; 16] = [0x11; 16];
const SCRIPT_RENDERER: [u8; 16] = [0x22; 16];

fn asset(bytes: [u8; 16]) -> AssetId {
    AssetId::from_uuid(uuid::Uuid::from_bytes(bytes))
}

/// Reset all thread-local dispatch state and build a world with a single
/// entity owning a "Camera2D" component with distinct, non-default fields.
fn setup() -> (World, FfiEntity) {
    exit_deferred();
    let _ = take_domain_commands();
    end_script_overlay();

    crate::register();
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    let entity = world.spawn();
    let cam = Camera2D::default()
        .with_zoom(1.0)
        .expect("valid zoom")
        .with_clear_color(acacia_core::Color::new(0.1, 0.2, 0.3, 1.0))
        .with_priority(2)
        .with_renderer(acacia_core::AssetRef::new(asset(LIVE_RENDERER)));
    world.add_component(entity, cam);
    (world, FfiEntity::from(entity))
}

fn camera(zoom: f32, priority: i32) -> FfiCamera2D {
    FfiCamera2D {
        zoom,
        clear_color_r: 0.4,
        clear_color_g: 0.5,
        clear_color_b: 0.6,
        clear_color_a: 1.0,
        viewport_x: 0.0,
        viewport_y: 0.0,
        viewport_width: 1.0,
        viewport_height: 1.0,
        target_texture: FfiTextureRef::default(),
        zone_anchor: FfiEntity(0),
        culling_mask: u32::MAX,
        zone_layers: u32::MAX,
        priority,
        clear_mode: 1,
        renderer_id: SCRIPT_RENDERER,
        scaling_mode: 0,
        framing_mode: 0,
        pixel_snap_mode: 0,
        reference_width: 320,
        reference_height: 180,
        upscale_filter: 0,
        smooth_camera: 0,
    }
}

fn get_cam(entity: FfiEntity) -> FfiCamera2D {
    let mut out = FfiCamera2D {
        zoom: 0.0,
        clear_color_r: 0.0,
        clear_color_g: 0.0,
        clear_color_b: 0.0,
        clear_color_a: 0.0,
        viewport_x: 0.0,
        viewport_y: 0.0,
        viewport_width: 0.0,
        viewport_height: 0.0,
        target_texture: FfiTextureRef::default(),
        zone_anchor: FfiEntity(0),
        culling_mask: 0,
        zone_layers: 0,
        priority: 0,
        clear_mode: 0,
        renderer_id: [0; 16],
        scaling_mode: 0,
        framing_mode: 0,
        pixel_snap_mode: 0,
        reference_width: 0,
        reference_height: 0,
        upscale_filter: 0,
        smooth_camera: 0,
    };
    let status = acacia_camera2d_get(entity, Out::from(&mut out));
    assert_eq!(status, StatusCode::Ok);
    out
}

fn set_cam(entity: FfiEntity, cam: FfiCamera2D) -> StatusCode {
    acacia_camera2d_set(entity, Some(&cam))
}

fn live_camera(world: &World, entity: FfiEntity) -> Camera2D {
    *world
        .get_component::<Camera2D>(acacia_core::Entity::from(entity))
        .unwrap()
}

#[test]
fn camera_2d_set_rejects_invalid_ffi_values() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        let mut cam = camera(1.0, 0);
        cam.zoom = 0.0;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);
        assert_eq!(acacia_camera2d_last_error(), Camera2DError::ZoomOutOfRange as u8);

        cam = camera(1.0, 0);
        cam.clear_color_a = f32::NAN;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.viewport_width = 0.0;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);
        assert_eq!(acacia_camera2d_last_error(), Camera2DError::ViewportOutOfRange as u8);

        assert_eq!(set_cam(entity, camera(1.0, 0)), StatusCode::Ok);
        assert_eq!(acacia_camera2d_last_error(), u8::MAX, "a call that works forgets it");

        cam = camera(1.0, 0);
        cam.clear_mode = 4;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.scaling_mode = 3;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.framing_mode = 4;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.pixel_snap_mode = 3;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.pixel_snap_mode = 254;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.reference_width = 0;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.reference_height = 0;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.upscale_filter = 3;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.upscale_filter = 254;
        assert_eq!(set_cam(entity, cam), StatusCode::InvalidArgument);

        cam = camera(1.0, 0);
        cam.smooth_camera = 2;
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
        assert_eq!(read.clear_color_r, 0.4);
        assert_eq!(read.viewport_width, 1.0);
        assert_eq!(read.clear_mode, 1);

        // Live component is untouched (write was only deferred + overlaid).
        let live = scope.with_mut(|world| live_camera(world, entity));
        assert_eq!(live.zoom(), 1.0, "live world must not be mutated");
        assert_eq!(live.priority(), 2, "live world must not be mutated");

        end_script_overlay();
        exit_deferred();
        let _ = take_domain_commands();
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
        let _ = take_domain_commands();
    })
    .expect("no world is bound");
}

/// Cross-phase visibility: a deferred camera write is NOT live during the
/// dispatch scope, but after `flush_domain_commands` the live component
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
                live_camera(world, entity).zoom(),
                1.0,
                "live world must not be mutated before flush"
            );
        });

        // The world pointer must be released before flush takes &mut world.
    })
    .expect("no world is bound");
    exit_deferred();
    flush_domain_commands(&mut world);

    let after = live_camera(&world, entity);
    assert_eq!(after.zoom(), 4.25, "next phase must observe the flushed write");
    assert_eq!(after.priority(), 8, "next phase must observe the flushed write");
    assert_eq!(
        after.clear_color(),
        acacia_core::Color::new(0.4, 0.5, 0.6, 1.0),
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
        assert_eq!(live.zoom(), 2.5, "live world reflects write immediately");
        assert_eq!(live.priority(), 4, "live world reflects write immediately");
        assert!(
            take_domain_commands().is_empty(),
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
    flush_domain_commands(&mut world);
    assert_eq!(
        live_camera(&world, entity).renderer(),
        acacia_core::AssetRef::new(asset(SCRIPT_RENDERER))
    );
}

#[test]
fn camera_2d_zone_layers_reach_the_live_component_and_deferred_overlay() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |scope| {
        assert_eq!(get_cam(entity).zone_layers, u32::MAX);

        let mut camera = camera(1.0, 0);
        camera.zone_layers = 0b1010;
        assert_eq!(set_cam(entity, camera), StatusCode::Ok);
        scope.with_mut(|world| assert_eq!(live_camera(world, entity).zone_layers().value(), 0b1010));

        enter_deferred();
        begin_script_overlay();
        camera.zone_layers = 0b0101;
        assert_eq!(set_cam(entity, camera), StatusCode::Ok);
        assert_eq!(get_cam(entity).zone_layers, 0b0101);
        scope.with_mut(|world| assert_eq!(live_camera(world, entity).zone_layers().value(), 0b1010));
        end_script_overlay();
    })
    .expect("no world is bound");
    exit_deferred();
    flush_domain_commands(&mut world);
    assert_eq!(live_camera(&world, entity).zone_layers().value(), 0b0101);
}

/// Every field written through the FFI reads back unchanged and
/// lands in the live component.
#[test]
fn camera_2d_round_trips_every_field_through_the_live_component() {
    let (mut world, entity) = setup();
    let target_ref =
        acacia_core::engine::texture_ref_from_parts(acacia_core::engine::TextureRefParts::RuntimeRenderTexture(0xfeed));
    let written = FfiCamera2D {
        zoom: 1.75,
        clear_color_r: 0.125,
        clear_color_g: 0.25,
        clear_color_b: 0.375,
        clear_color_a: 0.5,
        viewport_x: 0.125,
        viewport_y: 0.25,
        viewport_width: 0.5,
        viewport_height: 0.625,
        target_texture: FfiTextureRef::from(target_ref),
        zone_anchor: FfiEntity::from(acacia_core::Entity::new(42, 7)),
        culling_mask: 0b1100,
        zone_layers: 0b0011,
        priority: -3,
        clear_mode: 2,
        renderer_id: SCRIPT_RENDERER,
        scaling_mode: 1,
        framing_mode: 2,
        pixel_snap_mode: 2,
        reference_width: 640,
        reference_height: 360,
        upscale_filter: 1,
        smooth_camera: 1,
    };
    enter_world(&mut world, |_| {
        assert_eq!(set_cam(entity, written), StatusCode::Ok);
        assert_eq!(get_cam(entity), written);
    })
    .expect("no world is bound");
    let expected = Camera2D::default()
        .with_zoom(1.75)
        .expect("valid zoom")
        .with_clear_color(acacia_core::Color::new(0.125, 0.25, 0.375, 0.5))
        .with_viewport(acacia_render::CameraViewport {
            x: 0.125,
            y: 0.25,
            width: 0.5,
            height: 0.625,
        })
        .expect("valid viewport")
        .with_target_texture(target_ref)
        .unwrap()
        .with_culling_mask(RenderLayerMask::new(0b1100))
        .with_zone_layers(acacia_zone::ZoneLayerMask::new(0b0011))
        .with_priority(-3)
        .with_clear_mode(acacia_render::CameraClearMode::DepthOnly)
        .with_zone_anchor(Some(acacia_core::Entity::new(42, 7)))
        .with_scaling_mode(acacia_render2d::PixelScalingMode::PixelPerfectViewport)
        .with_reference_resolution(Vector2Int::new(640, 360))
        .expect("valid reference resolution")
        .with_framing_mode(acacia_render2d::PixelFramingMode::Crop)
        .with_pixel_snap_mode(Some(acacia_render2d::PixelSnapMode::Vertex))
        .with_upscale_filter(Some(acacia_render2d::PixelUpscaleFilter::SharpBilinear))
        .with_smooth_camera(true)
        .with_renderer(acacia_core::AssetRef::new(asset(SCRIPT_RENDERER)));
    assert_eq!(live_camera(&world, entity), expected);
}

#[test]
fn camera_2d_ffi_round_trips_unset_pixel_perfect_overrides_as_255() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        let initial = get_cam(entity);
        assert_eq!(initial.pixel_snap_mode, u8::MAX);
        assert_eq!(initial.upscale_filter, u8::MAX);

        let mut updated = initial;
        updated.pixel_snap_mode = 0;
        updated.upscale_filter = 1;
        assert_eq!(set_cam(entity, updated), StatusCode::Ok);
        assert_eq!(get_cam(entity).pixel_snap_mode, 0);
        assert_eq!(get_cam(entity).upscale_filter, 1);

        updated.pixel_snap_mode = u8::MAX;
        updated.upscale_filter = u8::MAX;
        assert_eq!(set_cam(entity, updated), StatusCode::Ok);
        assert_eq!(get_cam(entity).pixel_snap_mode, u8::MAX);
        assert_eq!(get_cam(entity).upscale_filter, u8::MAX);
    })
    .expect("no world is bound");
    let cam = live_camera(&world, entity);
    assert_eq!(cam.pixel_snap_mode(), None);
    assert_eq!(cam.upscale_filter(), None);
}

#[test]
fn camera_2d_null_arguments_report_uniform_errors() {
    let (mut world, entity) = setup();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_camera2d_get(entity, Out::null()), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            "out: null pointer"
        );
        assert_eq!(acacia_camera2d_set(entity, None), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            "data: null pointer"
        );
    })
    .expect("no world is bound");
}

/// The projection helpers used to dereference raw pointers inside a safe
/// function; they now take `In`/`Out` and refuse a null argument by name
/// before any adapter or world lookup.
#[test]
fn camera_2d_projection_rejects_null_arguments_by_name() {
    let (mut world, entity) = setup();
    let point = FfiVec2 { x: 1.0, y: 2.0 };
    let mut out = FfiVec2 { x: 0.0, y: 0.0 };
    let mut zoom = 0.0_f32;
    enter_world(&mut world, |_| {
        let expect = |status: StatusCode, message: &str| {
            assert_eq!(status, StatusCode::InvalidArgument, "{message}");
            assert_eq!(acacia_scripting_core::error_buffer::peek_last_error(), message);
        };
        expect(
            acacia_camera2d_screen_to_world(entity, None, Out::from(&mut out)),
            "screen_point: null pointer",
        );
        expect(
            acacia_camera2d_screen_to_world(entity, Some(&point), Out::null()),
            "out: null pointer",
        );
        expect(
            acacia_camera2d_world_to_screen(entity, None, Out::from(&mut out)),
            "world_point: null pointer",
        );
        expect(
            acacia_camera2d_fit_zoom(entity, None, Out::from(&mut zoom)),
            "world_size: null pointer",
        );
        expect(
            acacia_camera2d_fit_zoom(entity, Some(&point), Out::null()),
            "out: null pointer",
        );
    })
    .expect("no world is bound");
}

#[test]
fn camera_2d_target_texture_accepts_render_and_asset_and_refuses_bad_kinds() {
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

    let (mut world, entity) = setup();
    let render_ref = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(0x1000_0001));
    let asset_ref = texture_ref_from_parts(TextureRefParts::RenderTexture(AssetId::new()));
    let image_ref = texture_ref_from_parts(TextureRefParts::Texture(AssetId::new()));
    let runtime_ref = texture_ref_from_parts(TextureRefParts::RuntimeTexture(9));

    enter_world(&mut world, |_| {
        let mut cam = camera(1.0, 0);
        cam.target_texture = FfiTextureRef::from(render_ref);
        assert_eq!(set_cam(entity, cam), StatusCode::Ok);
        assert_eq!(get_cam(entity).target_texture, FfiTextureRef::from(render_ref));

        cam.target_texture = FfiTextureRef::from(asset_ref);
        assert_eq!(set_cam(entity, cam), StatusCode::Ok);
        assert_eq!(get_cam(entity).target_texture, FfiTextureRef::from(asset_ref));

        for bad in [
            FfiTextureRef::from(image_ref),
            FfiTextureRef::from(runtime_ref),
            FfiTextureRef {
                kind: 99,
                ..FfiTextureRef::default()
            },
        ] {
            let mut bad_cam = camera(2.0, 5);
            bad_cam.target_texture = bad;
            assert_eq!(set_cam(entity, bad_cam), StatusCode::InvalidArgument);
            assert_eq!(get_cam(entity).target_texture, FfiTextureRef::from(asset_ref));
        }

        enter_deferred();
        begin_script_overlay();
        let mut image_cam = camera(2.0, 5);
        image_cam.target_texture = FfiTextureRef::from(image_ref);
        assert_eq!(set_cam(entity, image_cam), StatusCode::InvalidArgument);
        assert_eq!(get_cam(entity).target_texture, FfiTextureRef::from(asset_ref));
        assert!(take_domain_commands().is_empty());

        let mut clear_cam = camera(1.0, 0);
        clear_cam.target_texture = FfiTextureRef::default();
        assert_eq!(set_cam(entity, clear_cam), StatusCode::Ok);
        assert_eq!(get_cam(entity).target_texture, FfiTextureRef::default());
        end_script_overlay();
        exit_deferred();
    })
    .expect("no world is bound");
    flush_domain_commands(&mut world);
    assert_eq!(
        live_camera(&world, entity).target_texture(),
        acacia_core::TextureRef::nil()
    );
}

#[test]
fn deferred_camera_writes_share_fifo_with_other_domain_commands() {
    use acacia_scripting_ffi::domain_commands::{push_domain_command, register_domain_command};

    struct RecordCamera(acacia_core::Entity);
    struct ObservedZooms(Vec<f32>);
    impl acacia_ecs::Resource for ObservedZooms {}

    register_domain_command::<RecordCamera>(|world, command| {
        let zoom = world.get_component::<Camera2D>(command.0).unwrap().zoom();
        world.resource_mut::<ObservedZooms>().0.push(zoom);
    });

    let (mut world, entity) = setup();
    let e = acacia_core::Entity::from(entity);
    world.insert_resource(ObservedZooms(Vec::new()));
    enter_world(&mut world, |_| {
        enter_deferred();
        begin_script_overlay();
        push_domain_command(RecordCamera(e));
        assert_eq!(set_cam(entity, camera(2.0, 4)), StatusCode::Ok);
        push_domain_command(RecordCamera(e));
        assert_eq!(set_cam(entity, camera(3.0, 5)), StatusCode::Ok);
        push_domain_command(RecordCamera(e));
        assert_eq!(get_cam(entity).zoom, 3.0);
        end_script_overlay();
    })
    .expect("no world is bound");
    exit_deferred();

    assert_eq!(live_camera(&world, entity).zoom(), 1.0);
    flush_domain_commands(&mut world);
    assert_eq!(world.resource::<ObservedZooms>().0, vec![1.0, 2.0, 3.0]);
    assert_eq!(live_camera(&world, entity).priority(), 5);
    assert!(take_domain_commands().is_empty());
}

#[test]
fn pixels_per_unit_get_reads_resource_defaults_when_absent_and_rejects_null() {
    let mut ppu = -1.0_f32;
    assert_eq!(acacia_pixels_per_unit_get((&mut ppu).into()), StatusCode::InternalError);

    let mut world = World::new();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_pixels_per_unit_get(Out::null()), StatusCode::InvalidArgument);
        assert_eq!(acacia_pixels_per_unit_get((&mut ppu).into()), StatusCode::Ok);
        assert_eq!(ppu, acacia_render2d::DEFAULT_PIXELS_PER_UNIT);
    })
    .expect("no world is bound");

    world.insert_resource(PixelsPerUnit::new(32.0));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_pixels_per_unit_get((&mut ppu).into()), StatusCode::Ok);
        assert_eq!(ppu, 32.0);
    })
    .expect("no world is bound");
}
