use crate::overlays::*;
use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector2};
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay};

#[test]
fn overlay_shadow_caster2d_record_get_round_trips() {
    begin_script_overlay();
    let entity = Entity::new(36, 1);
    assert!(overlay_get_shadow_caster(entity).is_none());
    let shape = vec![Vector2::new(0.0, 0.0), Vector2::new(1.0, 0.0), Vector2::new(0.5, 1.0)];
    overlay_record_shadow_caster(entity, shape.clone());

    assert_eq!(overlay_get_shadow_caster(entity), Some(shape));
    end_script_overlay();
}

#[test]
fn overlay_shadow_caster2d_begin_end_clears_and_isolates() {
    let a = Entity::new(37, 1);
    let b = Entity::new(38, 1);

    begin_script_overlay();
    overlay_record_shadow_caster(a, vec![Vector2::ONE]);
    assert!(overlay_get_shadow_caster(a).is_some());
    assert!(
        overlay_get_shadow_caster(b).is_none(),
        "writing a shadow caster for A must not create a pending entry for B"
    );
    end_script_overlay();

    assert!(
        overlay_get_shadow_caster(a).is_none(),
        "end_script_overlay must clear pending shadow caster writes"
    );

    begin_script_overlay();
    overlay_record_shadow_caster(a, vec![Vector2::ZERO]);
    begin_script_overlay();
    assert!(
        overlay_get_shadow_caster(a).is_none(),
        "begin_script_overlay must clear any prior pending shadow caster writes"
    );
    end_script_overlay();
}
