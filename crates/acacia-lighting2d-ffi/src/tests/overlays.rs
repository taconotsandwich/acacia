use crate::overlays::*;
use acacia_core::Entity;
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay};

use acacia_scripting_core::types::FfiLight2D;
use glam::Vec2;

fn sample_light2d(intensity: f32) -> FfiLight2D {
    FfiLight2D {
        light_type: acacia_scripting_core::types::FfiLightType2D::POINT,
        color_r: 0.1,
        color_g: 0.2,
        color_b: 0.3,
        intensity,
        radius: 5.0,
        falloff: 1.5,
        direction_x: 0.0,
        direction_y: 0.0,
    }
}

#[test]
fn overlay_light2d_record_get_round_trips() {
    begin_script_overlay();
    let entity = Entity::new(33, 1);
    assert!(overlay_get_light2d(entity).is_none());
    let light = sample_light2d(3.0);
    overlay_record_light2d(entity, light);

    assert_eq!(overlay_get_light2d(entity), Some(light));
    end_script_overlay();
}

#[test]
fn overlay_light2d_begin_end_clears_and_isolates() {
    let a = Entity::new(34, 1);
    let b = Entity::new(35, 1);

    begin_script_overlay();
    overlay_record_light2d(a, sample_light2d(1.0));
    assert!(overlay_get_light2d(a).is_some());
    assert!(
        overlay_get_light2d(b).is_none(),
        "writing 2D light for A must not create a pending entry for B"
    );
    end_script_overlay();

    assert!(
        overlay_get_light2d(a).is_none(),
        "end_script_overlay must clear pending 2D light writes"
    );

    begin_script_overlay();
    overlay_record_light2d(a, sample_light2d(2.0));
    begin_script_overlay();
    assert!(
        overlay_get_light2d(a).is_none(),
        "begin_script_overlay must clear any prior pending 2D light writes"
    );
    end_script_overlay();
}

#[test]
fn overlay_shadow_caster2d_record_get_round_trips() {
    begin_script_overlay();
    let entity = Entity::new(36, 1);
    assert!(overlay_get_shadow_caster2d(entity).is_none());
    let shape = vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(0.5, 1.0),
    ];
    overlay_record_shadow_caster2d(entity, shape.clone());

    assert_eq!(overlay_get_shadow_caster2d(entity), Some(shape));
    end_script_overlay();
}

#[test]
fn overlay_shadow_caster2d_begin_end_clears_and_isolates() {
    let a = Entity::new(37, 1);
    let b = Entity::new(38, 1);

    begin_script_overlay();
    overlay_record_shadow_caster2d(a, vec![Vec2::ONE]);
    assert!(overlay_get_shadow_caster2d(a).is_some());
    assert!(
        overlay_get_shadow_caster2d(b).is_none(),
        "writing a shadow caster for A must not create a pending entry for B"
    );
    end_script_overlay();

    assert!(
        overlay_get_shadow_caster2d(a).is_none(),
        "end_script_overlay must clear pending shadow caster writes"
    );

    begin_script_overlay();
    overlay_record_shadow_caster2d(a, vec![Vec2::ZERO]);
    begin_script_overlay();
    assert!(
        overlay_get_shadow_caster2d(a).is_none(),
        "begin_script_overlay must clear any prior pending shadow caster writes"
    );
    end_script_overlay();
}
