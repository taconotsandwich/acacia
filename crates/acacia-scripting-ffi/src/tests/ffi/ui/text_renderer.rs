use super::*;
use acacia_scripting_core::types::FfiColor;

fn data() -> FfiTextRenderer {
    FfiTextRenderer {
        font_id: [0; 16],
        font_size: 24.0,
        color: FfiColor {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        },
        sorting_order: 0,
        visible: 1,
        pixels_per_unit: 100.0,
        max_width: 0.0,
    }
}

#[test]
fn world_text_runtime_lifecycle_preserves_unicode_and_rejects_invalid_updates() {
    let mut world = setup();
    world.register_component::<acacia_ui::TextRenderer>("TextRenderer");
    let entity = FfiEntity::from(world.spawn());
    acacia_scripting_core::ffi::world_ptr::enter_world(&mut world, |_| {
        let mut config = data();
        let text = "Score 120 — 好";
        assert_eq!(
            unsafe {
                acacia_ui_text_renderer_add(entity, &config, text.as_ptr(), text.len() as i32)
            },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_ui_text_renderer_add(entity, &config, std::ptr::null(), 0) },
            StatusCode::AlreadyExists
        );
        let len = unsafe { acacia_ui_text_renderer_text_read(entity, std::ptr::null_mut(), 0) };
        assert_eq!(len, text.len() as i32);
        let mut short = [17; 2];
        assert_eq!(
            unsafe { acacia_ui_text_renderer_text_read(entity, short.as_mut_ptr(), 2) },
            len
        );
        assert_eq!(short, [17; 2]);
        let mut bytes = vec![0; len as usize];
        assert_eq!(
            unsafe { acacia_ui_text_renderer_text_read(entity, bytes.as_mut_ptr(), len) },
            len
        );
        assert_eq!(bytes, text.as_bytes());
        config.color.a = 0.5;
        config.sorting_order = -4;
        assert_eq!(
            unsafe { acacia_ui_text_renderer_set(entity, &config) },
            StatusCode::Ok
        );
        config.pixels_per_unit = 0.0;
        assert_eq!(
            unsafe { acacia_ui_text_renderer_set(entity, &config) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_ui_text_renderer_get(entity, &mut config) },
            StatusCode::Ok
        );
        assert_eq!(config.pixels_per_unit, 100.0);
        assert_eq!(config.color.a, 0.5);
        assert_eq!(config.sorting_order, -4);
        assert_eq!(
            unsafe { acacia_ui_text_renderer_text_read(entity, bytes.as_mut_ptr(), len) },
            len
        );
        assert_eq!(bytes, text.as_bytes());
        assert_eq!(
            unsafe { acacia_ui_text_renderer_text_set(entity, [0xff].as_ptr(), 1) },
            StatusCode::InvalidArgument
        );
        assert_eq!(
            unsafe { acacia_ui_text_renderer_text_set(entity, std::ptr::null(), 0) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_ui_text_renderer_text_read(entity, std::ptr::null_mut(), 0) },
            0
        );
        assert_eq!(acacia_ui_text_renderer_remove(entity), StatusCode::Ok);
        assert_eq!(
            acacia_ui_text_renderer_remove(entity),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            unsafe { acacia_ui_text_renderer_get(entity, &mut config) },
            StatusCode::ComponentNotFound
        );
    })
    .expect("no world is bound");
}

#[test]
fn world_text_deferred_sequence_reads_its_pending_component_before_flushing() {
    use crate::ffi::component_probe::acacia_component_exists;
    use acacia_scripting_core::script_commands::{
        DeferredCommandScope, begin_script_overlay, end_script_overlay, flush_core_commands,
    };
    let mut world = setup();
    world.register_component::<acacia_ui::TextRenderer>("TextRenderer");
    let entity = FfiEntity::from(world.spawn());
    acacia_scripting_core::ffi::world_ptr::enter_world(&mut world, |scope| {
        acacia_scripting_core::ffi::world_ptr::with_world(|world| {
            let scope = DeferredCommandScope::enter_without_write_access(world);
            begin_script_overlay();
            let mut config = data();
            assert_eq!(
                unsafe { acacia_ui_text_renderer_add(entity, &config, std::ptr::null(), 0) },
                StatusCode::Ok
            );
            assert_eq!(acacia_component_exists(entity, 65), StatusCode::Ok);
            assert!(
                world
                    .get_component::<acacia_ui::TextRenderer>(acacia_core::Entity::from(entity))
                    .is_none()
            );
            let text = "Score 42";
            assert_eq!(
                unsafe {
                    acacia_ui_text_renderer_text_set(entity, text.as_ptr(), text.len() as i32)
                },
                StatusCode::Ok
            );
            config.color.a = 0.25;
            config.sorting_order = 7;
            assert_eq!(
                unsafe { acacia_ui_text_renderer_set(entity, &config) },
                StatusCode::Ok
            );
            assert_eq!(
                unsafe { acacia_ui_text_renderer_get(entity, &mut config) },
                StatusCode::Ok
            );
            assert_eq!(config.color.a, 0.25);
            assert_eq!(config.sorting_order, 7);
            let mut output = [0; 8];
            assert_eq!(
                unsafe { acacia_ui_text_renderer_text_read(entity, output.as_mut_ptr(), 8) },
                8
            );
            assert_eq!(&output, text.as_bytes());
            assert_eq!(acacia_ui_text_renderer_remove(entity), StatusCode::Ok);
            assert_eq!(
                acacia_component_exists(entity, 65),
                StatusCode::ComponentNotFound
            );
            assert_eq!(
                unsafe { acacia_ui_text_renderer_get(entity, &mut config) },
                StatusCode::ComponentNotFound
            );
            assert_eq!(
                unsafe { acacia_ui_text_renderer_add(entity, &data(), b"new".as_ptr(), 3) },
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
                    .get_component::<acacia_ui::TextRenderer>(acacia_core::Entity::from(entity))
                    .is_none()
            );
            flush_core_commands(world);
            let result = world
                .get_component::<acacia_ui::TextRenderer>(acacia_core::Entity::from(entity))
                .unwrap();
            assert_eq!(result.text, "new");
            assert_eq!(result.color, [1.0; 4]);
            assert_eq!(result.sorting_order, 0);
        });
    })
    .expect("no world is bound");
}
