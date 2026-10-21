use super::*;

#[test]
fn overlay_records_position_field_only() {
    begin_script_overlay();
    let entity = Entity::new(3, 1);
    overlay_record_position(entity, Vec3::new(1.0, 2.0, 3.0));

    let pending = overlay_get(entity).expect("entity must have a pending entry");
    assert_eq!(pending.position, Some(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(pending.rotation, None, "rotation must stay unset");
    assert_eq!(pending.scale, None, "scale must stay unset");
    end_script_overlay();
}

#[test]
fn overlay_records_transform_all_fields() {
    begin_script_overlay();
    let entity = Entity::new(4, 1);
    let t = FfiTransform3D {
        position: crate::types::FfiVec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
        rotation: crate::types::FfiQuat {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        },
        scale: crate::types::FfiVec3 {
            x: 5.0,
            y: 6.0,
            z: 7.0,
        },
    };
    overlay_record_transform(entity, t);

    let pending = overlay_get(entity).expect("entity must have a pending entry");
    assert_eq!(pending.position, Some(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(pending.rotation, Some(Quat::from_xyzw(0.0, 0.0, 0.0, 1.0)));
    assert_eq!(pending.scale, Some(Vec3::new(5.0, 6.0, 7.0)));
    end_script_overlay();
}

#[test]
fn overlay_3d_persists_between_callbacks_and_clears_at_packet_end() {
    let entity = Entity::new(5, 1);

    begin_script_overlay();
    overlay_record_position(entity, Vec3::new(1.0, 1.0, 1.0));
    assert!(overlay_get(entity).is_some());
    end_script_overlay();

    assert!(
        overlay_get(entity).is_none(),
        "end_script_overlay must clear pending writes"
    );

    // A subsequent callback keeps successful phase-batched transforms visible.
    begin_script_overlay();
    overlay_record_position(entity, Vec3::new(2.0, 2.0, 2.0));
    begin_script_overlay();
    assert_eq!(
        overlay_get(entity).and_then(|pending| pending.position),
        Some(Vec3::new(2.0, 2.0, 2.0)),
        "begin_script_overlay must preserve phase-batched 3D writes"
    );
    end_script_overlay();
    assert!(overlay_get(entity).is_none());
}

#[test]
fn overlay_isolates_entities() {
    begin_script_overlay();
    let a = Entity::new(6, 1);
    let b = Entity::new(7, 1);
    overlay_record_position(a, Vec3::new(9.0, 0.0, 0.0));

    assert_eq!(
        overlay_get(a).unwrap().position,
        Some(Vec3::new(9.0, 0.0, 0.0))
    );
    assert!(
        overlay_get(b).is_none(),
        "writing entity A must not create a pending entry for B"
    );
    end_script_overlay();
}

fn sample_rigidbody(gravity_scale: f32) -> FfiRigidbody3D {
    FfiRigidbody3D {
        gravity_scale,
        linear_damping: 0.0,
        angular_damping: 0.0,
        mass_override: 0.0,
        freeze_rotation: crate::types::FfiBVec3 { x: 0, y: 0, z: 0 },
        freeze_position: crate::types::FfiBVec3 { x: 0, y: 0, z: 0 },
        body_type: crate::types::FfiBodyType3D::DYNAMIC,
        ccd_enabled: 0,
        has_mass_override: 0,
    }
}

#[test]
fn overlay_camera_record_get_round_trips() {
    begin_script_overlay();
    let entity = Entity::new(10, 1);
    let cam = PendingCamera3D {
        fov: 1.25,
        priority: 7,
        ..Default::default()
    };
    overlay_record_camera(entity, cam);

    assert_eq!(overlay_get_camera(entity), Some(cam));
    end_script_overlay();
}

#[test]
fn overlay_rigidbody_record_get_round_trips() {
    begin_script_overlay();
    let entity = Entity::new(11, 1);
    let rb = sample_rigidbody(3.5);
    overlay_record_rigidbody(entity, rb);

    assert_eq!(overlay_get_rigidbody(entity), Some(rb));
    end_script_overlay();
}

fn sample_light(intensity: f32) -> FfiLight {
    FfiLight {
        light_type: crate::types::FfiLightType::POINT,
        color_r: 0.5,
        color_g: 0.6,
        color_b: 0.7,
        intensity,
        range: 10.0,
        inner_angle: 0.1,
        outer_angle: 0.2,
        casts_shadows: 1,
        contact_shadows: 0,
        angular_diameter: 0.53,
        source_radius: 0.0,
        shadow_resolution: 1024,
        size_x: 0.0,
        size_y: 0.0,
        radius: 0.0,
        luminance: 0.0,
        atmosphere_light: crate::FfiAtmosphereLight::NONE,
    }
}

#[test]
fn overlay_light_record_get_round_trips() {
    begin_script_overlay();
    let entity = Entity::new(30, 1);
    assert!(overlay_get_light(entity).is_none());
    let light = sample_light(2.0);
    overlay_record_light(entity, light);

    assert_eq!(overlay_get_light(entity), Some(light));
    end_script_overlay();
}

#[test]
fn overlay_light_begin_end_clears_and_isolates() {
    let a = Entity::new(31, 1);
    let b = Entity::new(32, 1);

    begin_script_overlay();
    overlay_record_light(a, sample_light(1.0));
    assert!(overlay_get_light(a).is_some());
    assert!(
        overlay_get_light(b).is_none(),
        "writing light for A must not create a pending entry for B"
    );
    end_script_overlay();

    assert!(
        overlay_get_light(a).is_none(),
        "end_script_overlay must clear pending light writes"
    );

    // A fresh begin must also start empty even without an intervening end.
    begin_script_overlay();
    overlay_record_light(a, sample_light(2.0));
    begin_script_overlay();
    assert!(
        overlay_get_light(a).is_none(),
        "begin_script_overlay must clear any prior pending light writes"
    );
    end_script_overlay();
}

#[test]
fn overlay_begin_end_clears_camera_and_rigidbody() {
    let entity = Entity::new(12, 1);

    begin_script_overlay();
    overlay_record_camera(entity, PendingCamera3D::default());
    overlay_record_rigidbody(entity, sample_rigidbody(1.0));
    assert!(overlay_get_camera(entity).is_some());
    assert!(overlay_get_rigidbody(entity).is_some());
    end_script_overlay();

    assert!(
        overlay_get_camera(entity).is_none(),
        "end_script_overlay must clear pending camera writes"
    );
    assert!(
        overlay_get_rigidbody(entity).is_none(),
        "end_script_overlay must clear pending rigidbody writes"
    );

    // A fresh begin must also start empty even without an intervening end.
    begin_script_overlay();
    overlay_record_camera(entity, PendingCamera3D::default());
    overlay_record_rigidbody(entity, sample_rigidbody(1.0));
    begin_script_overlay();
    assert!(
        overlay_get_camera(entity).is_none(),
        "begin_script_overlay must clear any prior pending camera writes"
    );
    assert!(
        overlay_get_rigidbody(entity).is_none(),
        "begin_script_overlay must clear any prior pending rigidbody writes"
    );
    end_script_overlay();
}

#[test]
fn overlay_camera_and_rigidbody_isolate_entities() {
    begin_script_overlay();
    let a = Entity::new(13, 1);
    let b = Entity::new(14, 1);
    overlay_record_camera(a, PendingCamera3D::default());
    overlay_record_rigidbody(a, sample_rigidbody(2.0));

    assert!(overlay_get_camera(a).is_some());
    assert!(overlay_get_rigidbody(a).is_some());
    assert!(
        overlay_get_camera(b).is_none(),
        "writing camera for A must not create a pending entry for B"
    );
    assert!(
        overlay_get_rigidbody(b).is_none(),
        "writing rigidbody for A must not create a pending entry for B"
    );
    end_script_overlay();
}
