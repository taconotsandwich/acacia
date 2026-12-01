use crate::ffi_types::{FfiBVec2, FfiRigidbody2D};
use crate::overlays::*;
use acacia_core::Entity;
use acacia_scripting_core::FfiBodyType;
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay};

fn sample_rigidbody_2d(gravity_scale: f32) -> FfiRigidbody2D {
    FfiRigidbody2D {
        gravity_scale,
        linear_damping: 0.0,
        angular_damping: 0.0,
        mass_override: 0.0,
        world_id: 0,
        freeze_position: FfiBVec2 { x: 0, y: 0 },
        body_type: FfiBodyType::DYNAMIC,
        freeze_rotation: 0,
        ccd_enabled: 0,
        has_mass_override: 0,
        interpolation: 0,
    }
}

#[test]
fn overlay_rigidbody_2d_record_get_round_trips() {
    begin_script_overlay();
    let entity = Entity::new(15, 1);
    let rb = sample_rigidbody_2d(4.25);
    overlay_record_rigidbody_2d(entity, rb);

    assert_eq!(overlay_get_rigidbody_2d(entity), Some(rb));
    end_script_overlay();
}

#[test]
fn overlay_2d_rigidbody_begin_end_clears_and_isolates() {
    let a = Entity::new(16, 1);
    let b = Entity::new(17, 1);

    begin_script_overlay();
    overlay_record_rigidbody_2d(a, sample_rigidbody_2d(1.0));
    assert!(overlay_get_rigidbody_2d(a).is_some());
    assert!(
        overlay_get_rigidbody_2d(b).is_none(),
        "writing rigidbody for A must not create a pending entry for B"
    );
    end_script_overlay();

    assert!(
        overlay_get_rigidbody_2d(a).is_none(),
        "end_script_overlay must clear pending 2D rigidbody writes"
    );

    // A fresh begin must also start empty even without an intervening end.
    begin_script_overlay();
    overlay_record_rigidbody_2d(a, sample_rigidbody_2d(2.0));
    begin_script_overlay();
    assert!(
        overlay_get_rigidbody_2d(a).is_none(),
        "begin_script_overlay must clear any prior pending 2D rigidbody writes"
    );
    end_script_overlay();
}
