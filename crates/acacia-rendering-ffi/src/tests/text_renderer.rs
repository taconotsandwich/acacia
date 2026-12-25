use acacia_ecs::World;
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

fn setup() -> World {
    let mut world = World::new();
    world.register_component::<acacia_render::TextRenderer>("TextRenderer");
    world
}

fn renderer_of(entity: FfiEntity) -> Result<FfiTextRenderer, StatusCode> {
    let mut out = FfiTextRenderer {
        pixels_per_unit: 0.0,
        ..data()
    };
    match acacia_text_renderer_get(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

fn data() -> FfiTextRenderer {
    FfiTextRenderer {
        font_id: [0; 16],
        font_size: 24.0,
        color: acacia_core::Color::WHITE,
        sort_layer: 1,
        sort_order: 0,
        visible: 1,
        pixels_per_unit: 100.0,
        max_width: 0.0,
        raster_mode: 1,
    }
}

#[test]
fn text_arguments_name_the_parameter() {
    let entity = FfiEntity(1);
    // SAFETY: a null text with a length is refused before it is read.
    let status = unsafe { acacia_text_renderer_add(entity, Some(&data()), std::ptr::null(), 3) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "text: null pointer with length 3");
    // SAFETY: a negative length is refused before the text is read.
    let status = unsafe { acacia_text_renderer_text_set(entity, std::ptr::null(), -1) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "text: negative length -1");
    // SAFETY: `[0xff]` is readable for its one byte.
    let status = unsafe { acacia_text_renderer_text_set(entity, [0xff].as_ptr(), 1) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "text: invalid UTF-8 at byte 0");
    // SAFETY: a negative capacity is refused before the buffer is touched.
    let len = unsafe { acacia_text_renderer_text_read(entity, std::ptr::null_mut(), -1) };
    assert_eq!(len, -1);
    assert_eq!(peek_last_error(), "out_text: negative length -1");
}

#[test]
fn visible_is_zero_or_one() {
    let mut world = setup();
    let entity = FfiEntity::from(world.spawn());
    enter_world(&mut world, |_| {
        let hidden = FfiTextRenderer { visible: 0, ..data() };
        assert_eq!(
            // SAFETY: a zero length never reads the text.
            unsafe { acacia_text_renderer_add(entity, Some(&hidden), std::ptr::null(), 0) },
            StatusCode::Ok
        );
        assert_eq!(renderer_of(entity).map(|renderer| renderer.visible), Ok(0));

        let unknown = FfiTextRenderer { visible: 2, ..data() };
        assert_eq!(
            acacia_text_renderer_set(entity, Some(&unknown)),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "Visible must be zero or one");
        assert_eq!(
            renderer_of(entity).map(|renderer| renderer.visible),
            Ok(0),
            "a refused update leaves the renderer as it was"
        );
    })
    .expect("no world is bound");
}

#[test]
fn raster_mode_round_trips_and_refuses_unknown_ordinals() {
    let mut world = setup();
    let entity = FfiEntity::from(world.spawn());
    enter_world(&mut world, |_| {
        let initial = data();
        assert_eq!(
            // SAFETY: a zero length never reads the text.
            unsafe { acacia_text_renderer_add(entity, Some(&initial), std::ptr::null(), 0) },
            StatusCode::Ok
        );
        assert_eq!(renderer_of(entity).map(|renderer| renderer.raster_mode), Ok(1));

        for raw in [0_u8, 2_u8, 1_u8] {
            let next = FfiTextRenderer {
                raster_mode: raw,
                ..initial
            };
            assert_eq!(acacia_text_renderer_set(entity, Some(&next)), StatusCode::Ok);
            assert_eq!(renderer_of(entity).map(|renderer| renderer.raster_mode), Ok(raw));
        }

        let invalid = FfiTextRenderer {
            raster_mode: 3,
            ..initial
        };
        assert_eq!(
            acacia_text_renderer_set(entity, Some(&invalid)),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            peek_last_error(),
            "RasterMode must be Smooth (0), Sdf (1), or Pixel (2)"
        );
        assert_eq!(renderer_of(entity).map(|renderer| renderer.raster_mode), Ok(1));
    })
    .expect("no world is bound");
}

#[test]
fn world_text_runtime_lifecycle_preserves_unicode_and_rejects_invalid_updates() {
    let mut world = setup();
    let entity = FfiEntity::from(world.spawn());
    enter_world(&mut world, |_| {
        let mut config = data();
        let text = "Score 120 — 好";
        assert_eq!(
            // SAFETY: `text` is readable for its whole length.
            unsafe { acacia_text_renderer_add(entity, Some(&config), text.as_ptr(), text.len() as i32) },
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: a zero length never reads the text.
            unsafe { acacia_text_renderer_add(entity, Some(&config), std::ptr::null(), 0) },
            StatusCode::AlreadyExists
        );
        // SAFETY: a null buffer is a size query and is never written.
        let len = unsafe { acacia_text_renderer_text_read(entity, std::ptr::null_mut(), 0) };
        assert_eq!(len, text.len() as i32);
        let mut short = [17; 2];
        assert_eq!(
            // SAFETY: `short` is writable for its 2 bytes.
            unsafe { acacia_text_renderer_text_read(entity, short.as_mut_ptr(), 2) },
            len
        );
        assert_eq!(short, [17; 2]);
        let mut bytes = vec![0; len as usize];
        assert_eq!(
            // SAFETY: `bytes` is writable for `len` bytes.
            unsafe { acacia_text_renderer_text_read(entity, bytes.as_mut_ptr(), len) },
            len
        );
        assert_eq!(bytes, text.as_bytes());
        config.color.a = 0.5;
        config.sort_order = -4;
        assert_eq!(acacia_text_renderer_set(entity, Some(&config)), StatusCode::Ok);
        config.pixels_per_unit = 0.0;
        assert_eq!(
            acacia_text_renderer_set(entity, Some(&config)),
            StatusCode::InvalidArgument
        );
        config = renderer_of(entity).expect("the renderer reads back");
        assert_eq!(config.pixels_per_unit, 100.0);
        assert_eq!(config.color.a, 0.5);
        assert_eq!(config.sort_order, -4);
        assert_eq!(
            // SAFETY: `bytes` is writable for `len` bytes.
            unsafe { acacia_text_renderer_text_read(entity, bytes.as_mut_ptr(), len) },
            len
        );
        assert_eq!(bytes, text.as_bytes());
        assert_eq!(
            // SAFETY: `[0xff]` is readable for its one byte.
            unsafe { acacia_text_renderer_text_set(entity, [0xff].as_ptr(), 1) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: a zero length never reads the text.
            unsafe { acacia_text_renderer_text_set(entity, std::ptr::null(), 0) },
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: a null buffer is a size query and is never written.
            unsafe { acacia_text_renderer_text_read(entity, std::ptr::null_mut(), 0) },
            0
        );
        assert_eq!(acacia_text_renderer_remove(entity), StatusCode::Ok);
        assert_eq!(acacia_text_renderer_remove(entity), StatusCode::ComponentNotFound);
        assert_eq!(renderer_of(entity).err(), Some(StatusCode::ComponentNotFound));
    })
    .expect("no world is bound");
}

#[test]
fn world_text_deferred_sequence_reads_its_pending_component_before_flushing() {
    use acacia_scripting_core::script_commands::{
        DeferredCommandScope, begin_script_overlay, end_script_overlay, flush_core_commands,
    };
    use acacia_scripting_ffi::ffi::component_probe::acacia_component_exists;
    let mut world = setup();
    crate::register();
    let entity = FfiEntity::from(world.spawn());
    enter_world(&mut world, |scope| {
        acacia_scripting_core::ffi::world_ptr::with_world(|world| {
            let scope = DeferredCommandScope::enter_without_write_access(world);
            begin_script_overlay();
            let mut config = data();
            assert_eq!(
                // SAFETY: a zero length never reads the text.
                unsafe { acacia_text_renderer_add(entity, Some(&config), std::ptr::null(), 0) },
                StatusCode::Ok
            );
            assert_eq!(acacia_component_exists(entity, 65), StatusCode::Ok);
            assert!(
                world
                    .get_component::<acacia_render::TextRenderer>(acacia_core::Entity::from(entity))
                    .is_none()
            );
            let text = "Score 42";
            assert_eq!(
                // SAFETY: `text` is readable for its whole length.
                unsafe { acacia_text_renderer_text_set(entity, text.as_ptr(), text.len() as i32) },
                StatusCode::Ok
            );
            config.color.a = 0.25;
            config.sort_order = 7;
            assert_eq!(acacia_text_renderer_set(entity, Some(&config)), StatusCode::Ok);
            config = renderer_of(entity).expect("the renderer reads back");
            assert_eq!(config.color.a, 0.25);
            assert_eq!(config.sort_order, 7);
            let mut output = [0; 8];
            assert_eq!(
                // SAFETY: `output` is writable for its 8 bytes.
                unsafe { acacia_text_renderer_text_read(entity, output.as_mut_ptr(), 8) },
                8
            );
            assert_eq!(&output, text.as_bytes());
            assert_eq!(acacia_text_renderer_remove(entity), StatusCode::Ok);
            assert_eq!(acacia_component_exists(entity, 65), StatusCode::ComponentNotFound);
            assert_eq!(renderer_of(entity).err(), Some(StatusCode::ComponentNotFound));
            assert_eq!(
                // SAFETY: `b"new"` is readable for its 3 bytes.
                unsafe { acacia_text_renderer_add(entity, Some(&data()), b"new".as_ptr(), 3) },
                StatusCode::Ok
            );
            assert_eq!(acacia_component_exists(entity, 65), StatusCode::Ok);
            scope.commit();
            end_script_overlay();
        })
        .unwrap();
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<acacia_render::TextRenderer>(acacia_core::Entity::from(entity))
                    .is_none()
            );
            flush_core_commands(world);
            let result = world
                .get_component::<acacia_render::TextRenderer>(acacia_core::Entity::from(entity))
                .unwrap();
            assert_eq!(result.text(), "new");
            assert_eq!(result.color(), acacia_core::Color::WHITE);
            assert_eq!(result.sort_layer(), acacia_app::SortLayer::new(1));
            assert_eq!(result.sort_order(), acacia_app::SortOrder::new(0));
        });
    })
    .expect("no world is bound");
}
