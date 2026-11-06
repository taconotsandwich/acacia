use super::*;

fn face(name: &str) -> AssetId {
    AssetId::from_stable_name(&format!("test://sky/{name}"))
}

fn complete_sky() -> SkyCubemap {
    SkyCubemap {
        positive_x: face("px"),
        negative_x: face("nx"),
        positive_y: face("py"),
        negative_y: face("ny"),
        positive_z: face("pz"),
        negative_z: face("nz"),
        luminance: 2.0,
        rotation: 31.0,
    }
}

#[test]
fn the_default_sky_has_no_cubemap_yet() {
    let sky = SkyCubemap::default();

    assert!(sky.validate().is_ok());
    assert_eq!(sky.faces(), [AssetId::NIL; 6]);
    assert_eq!(sky.cubemap(), None);
    assert_eq!(sky.luminance, 1.0);
}

#[test]
fn the_faces_come_in_cube_layer_order() {
    let sky = complete_sky();

    assert_eq!(
        sky.cubemap(),
        Some([
            face("px"),
            face("nx"),
            face("py"),
            face("ny"),
            face("pz"),
            face("nz"),
        ])
    );
}

#[test]
fn a_sky_missing_any_face_has_no_cubemap() {
    for missing in 0..6 {
        let mut faces = complete_sky().faces();
        faces[missing] = AssetId::NIL;
        let [
            positive_x,
            negative_x,
            positive_y,
            negative_y,
            positive_z,
            negative_z,
        ] = faces;
        let sky = SkyCubemap {
            positive_x,
            negative_x,
            positive_y,
            negative_y,
            positive_z,
            negative_z,
            luminance: 1.0,
            rotation: 0.0,
        };

        assert!(sky.validate().is_ok(), "an unset face is not an error");
        assert_eq!(sky.cubemap(), None, "face {missing} is unset");
    }
}

#[test]
fn luminance_must_be_finite_and_non_negative() {
    for luminance in [-1.0, f32::NAN, f32::INFINITY] {
        let sky = SkyCubemap {
            luminance,
            ..complete_sky()
        };

        let error = sky
            .validate()
            .expect_err("an unusable luminance is refused");
        assert_eq!(error.field, "luminance");
        assert!(
            error
                .to_string()
                .starts_with("SkyCubemap luminance must be")
        );
    }
    let dark = SkyCubemap {
        luminance: 0.0,
        ..complete_sky()
    };
    assert!(dark.validate().is_ok());
}

#[test]
fn serialized_skies_round_trip_and_fill_missing_fields_with_defaults() {
    let sky = complete_sky();
    let json = serde_json::to_string(&sky).unwrap();
    assert_eq!(serde_json::from_str::<SkyCubemap>(&json).unwrap(), sky);

    let sparse: SkyCubemap = serde_json::from_str(r#"{"luminance": 0.5}"#).unwrap();
    assert_eq!(
        sparse,
        SkyCubemap {
            luminance: 0.5,
            ..SkyCubemap::default()
        }
    );
}

#[test]
fn deserialization_refuses_a_sky_with_negative_luminance() {
    let error = serde_json::from_str::<SkyCubemap>(r#"{"luminance": -2.0}"#)
        .expect_err("a negative luminance must not load");
    assert!(error.to_string().contains("SkyCubemap luminance must be"));
}

#[test]
fn rotation_accepts_finite_yaw_and_rejects_non_finite_values_at_scene_load() {
    for rotation in [-450.0, 0.0, 90.0, f32::MAX] {
        let sky = SkyCubemap {
            rotation,
            ..complete_sky()
        };
        assert!(sky.validate().is_ok());
        let encoded = serde_json::to_string(&sky).unwrap();
        assert_eq!(serde_json::from_str::<SkyCubemap>(&encoded).unwrap(), sky);
    }
    for rotation in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            SkyCubemap {
                rotation,
                ..complete_sky()
            }
            .validate()
            .unwrap_err()
            .field,
            "rotation"
        );
    }
    assert_eq!(
        serde_json::from_str::<SkyCubemap>("{}").unwrap().rotation,
        0.0
    );
}
