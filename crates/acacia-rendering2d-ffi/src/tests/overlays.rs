use crate::overlays::*;
use acacia_core::{Color, Entity};
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay};

fn sample_camera_2d(zoom: f32) -> PendingCamera2D {
    PendingCamera2D {
        zoom,
        viewport_width: 1.0,
        viewport_height: 1.0,
        culling_mask: u32::MAX,
        clear_mode: 1,
        ..Default::default()
    }
}

#[test]
fn overlay_camera_2d_record_get_round_trips() {
    begin_script_overlay();
    let entity = Entity::new(18, 1);
    let cam = sample_camera_2d(5.5);
    overlay_record_camera_2d(entity, cam);

    assert_eq!(overlay_get_camera_2d(entity), Some(cam));
    end_script_overlay();
}

#[test]
fn overlay_2d_camera_begin_end_clears_and_isolates() {
    let a = Entity::new(19, 1);
    let b = Entity::new(26, 1);

    begin_script_overlay();
    overlay_record_camera_2d(a, sample_camera_2d(1.0));
    assert!(overlay_get_camera_2d(a).is_some());
    assert!(
        overlay_get_camera_2d(b).is_none(),
        "writing camera for A must not create a pending entry for B"
    );
    end_script_overlay();

    assert!(
        overlay_get_camera_2d(a).is_none(),
        "end_script_overlay must clear pending 2D camera writes"
    );

    // A fresh begin must also start empty even without an intervening end.
    begin_script_overlay();
    overlay_record_camera_2d(a, sample_camera_2d(2.0));
    begin_script_overlay();
    assert!(
        overlay_get_camera_2d(a).is_none(),
        "begin_script_overlay must clear any prior pending 2D camera writes"
    );
    end_script_overlay();
}

#[test]
fn sprite_field_writes_merge_and_lifecycle_replaces_pending_fields() {
    let entity = Entity::new(42, 1);
    let sprite = acacia_core::AssetId::default();
    begin_script_overlay();
    overlay_record_sprite_renderer_color(entity, Color::new(0.25, 0.25, 0.25, 0.25));
    overlay_record_sprite_renderer_flip_x(entity, true);
    let pending = overlay_get_sprite_renderer(entity).unwrap();
    assert_eq!(pending.color, Some(Color::new(0.25, 0.25, 0.25, 0.25)));
    assert_eq!(pending.flip_x, Some(true));
    assert_eq!(pending.present, None);

    overlay_record_sprite_renderer_add(entity, sprite);
    let pending = overlay_get_sprite_renderer(entity).unwrap();
    assert_eq!(pending.present, Some(true));
    assert_eq!(pending.sprite, Some(sprite));
    assert_eq!(pending.color, Some(Color::WHITE));
    assert_eq!(pending.flip_x, Some(false));

    overlay_record_sprite_renderer_remove(entity);
    overlay_record_sprite_renderer_fill(entity, Color::new(0.5, 0.5, 0.5, 0.5));
    let pending = overlay_get_sprite_renderer(entity).unwrap();
    assert_eq!(pending.present, Some(false));
    assert_eq!(pending.sprite, None);
    assert_eq!(pending.color, None);
    assert_eq!(pending.fill, Some(Color::new(0.5, 0.5, 0.5, 0.5)));

    begin_script_overlay();
    assert!(overlay_get_sprite_renderer(entity).is_none());
    overlay_record_sprite_renderer_add(entity, sprite);
    end_script_overlay();
    assert!(overlay_get_sprite_renderer(entity).is_none());
}
