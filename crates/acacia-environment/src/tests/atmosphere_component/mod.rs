use acacia_core::engine::ToGlam;
use glam::Vec3;

use super::*;

fn assert_close(actual: Vec3, expected: Vec3, tolerance: f32) {
    assert!(
        (actual - expected).abs().max_element() <= tolerance,
        "{actual} differs from {expected} by more than {tolerance}"
    );
}

#[test]
fn the_default_atmosphere_is_earths_medium() {
    let atmosphere = Atmosphere::default();
    let medium = atmosphere.medium();
    let earth = AtmosphereMedium::EARTH;

    assert!(atmosphere.validate().is_ok());
    assert_eq!(medium.bottom_radius, earth.bottom_radius);
    assert_eq!(medium.top_radius, earth.top_radius);
    assert_close(
        medium.rayleigh_scattering.to_glam(),
        earth.rayleigh_scattering.to_glam(),
        0.0,
    );
    assert_close(medium.mie_scattering.to_glam(), earth.mie_scattering.to_glam(), 0.0);
    assert_close(medium.mie_absorption.to_glam(), earth.mie_absorption.to_glam(), 1e-9);
    assert_close(medium.ozone_absorption.to_glam(), earth.ozone_absorption.to_glam(), 0.0);
    assert_close(medium.ground_albedo.to_glam(), earth.ground_albedo.to_glam(), 0.0);
    assert_eq!(medium.rayleigh_scale_height, earth.rayleigh_scale_height);
    assert_eq!(medium.mie_scale_height, earth.mie_scale_height);
    assert_eq!(medium.mie_anisotropy, earth.mie_anisotropy);
}

#[test]
fn haze_scales_what_the_aerosols_scatter_and_absorb_together() {
    let clear = Atmosphere::default().medium();
    let hazy = Atmosphere {
        haze: 3.0,
        ..Atmosphere::default()
    }
    .medium();
    let clean = Atmosphere {
        haze: 0.0,
        ..Atmosphere::default()
    }
    .medium();

    assert_close(
        hazy.mie_scattering.to_glam(),
        (clear.mie_scattering * 3.0).to_glam(),
        1e-9,
    );
    assert_close(
        hazy.mie_absorption.to_glam(),
        (clear.mie_absorption * 3.0).to_glam(),
        1e-9,
    );
    assert_close(
        hazy.rayleigh_scattering.to_glam(),
        clear.rayleigh_scattering.to_glam(),
        0.0,
    );
    assert_eq!(clean.mie_scattering, Vector3::ZERO);
    assert_eq!(clean.mie_absorption, Vector3::ZERO);
}

#[test]
fn a_hazier_sky_lets_less_light_reach_the_ground() {
    let earth = AtmosphereMedium::EARTH;
    let zenith = |haze: f32| {
        Atmosphere {
            haze,
            ..Atmosphere::default()
        }
        .medium()
        .transmittance_to_top(earth.bottom_radius, 1.0)
    };

    assert!(zenith(0.0).to_glam().cmpgt(zenith(1.0).to_glam()).all());
    assert!(zenith(1.0).to_glam().cmpgt(zenith(4.0).to_glam()).all());
}

#[test]
fn the_planet_size_follows_its_radius_and_thickness() {
    let atmosphere = Atmosphere {
        planet_radius: 3390.0,
        thickness: 60.0,
        ..Atmosphere::default()
    };
    let medium = atmosphere.medium();

    assert_eq!(medium.bottom_radius, 3390.0);
    assert_eq!(medium.top_radius, 3450.0);
}

#[test]
fn altitude_is_height_above_sea_level_in_kilometres() {
    let atmosphere = Atmosphere {
        sea_level: -250.0,
        ..Atmosphere::default()
    };

    assert_eq!(atmosphere.altitude(-250.0), 0.0);
    assert!((atmosphere.altitude(1750.0) - 2.0).abs() < 1e-6);
}

#[test]
fn validation_names_the_first_field_out_of_range() {
    let cases: [(&str, Atmosphere); 9] = [
        (
            "sea_level",
            Atmosphere {
                sea_level: f32::NAN,
                ..Atmosphere::default()
            },
        ),
        (
            "planet_radius",
            Atmosphere {
                planet_radius: 0.0,
                ..Atmosphere::default()
            },
        ),
        (
            "thickness",
            Atmosphere {
                thickness: -1.0,
                ..Atmosphere::default()
            },
        ),
        (
            "thickness",
            Atmosphere {
                planet_radius: f32::MAX,
                thickness: f32::MAX,
                ..Atmosphere::default()
            },
        ),
        (
            "rayleigh",
            Atmosphere {
                rayleigh: Vector3::new(1e-3, -1e-3, 1e-3),
                ..Atmosphere::default()
            },
        ),
        (
            "mie",
            Atmosphere {
                mie: Vector3::splat(f32::INFINITY),
                ..Atmosphere::default()
            },
        ),
        (
            "ozone",
            Atmosphere {
                ozone: Vector3::new(0.0, 0.0, f32::NAN),
                ..Atmosphere::default()
            },
        ),
        (
            "haze",
            Atmosphere {
                haze: -0.5,
                ..Atmosphere::default()
            },
        ),
        (
            "ground_albedo",
            Atmosphere {
                ground_albedo: Vector3::new(0.3, 1.5, 0.3),
                ..Atmosphere::default()
            },
        ),
    ];

    for (field, atmosphere) in cases {
        let error = atmosphere.validate().expect_err(field);
        assert_eq!(error.field, field);
        assert!(error.to_string().starts_with(&format!("Atmosphere {field} must be")));
    }
}

#[test]
fn serialized_atmospheres_round_trip_and_fill_missing_fields_with_earths() {
    let atmosphere = Atmosphere {
        sea_level: 12.0,
        haze: 2.5,
        ground_albedo: Vector3::new(0.1, 0.2, 0.3),
        ..Atmosphere::default()
    };
    let json = serde_json::to_string(&atmosphere).unwrap();
    assert_eq!(serde_json::from_str::<Atmosphere>(&json).unwrap(), atmosphere);

    let sparse: Atmosphere = serde_json::from_str(r#"{"haze": 0.5}"#).unwrap();
    assert_eq!(
        sparse,
        Atmosphere {
            haze: 0.5,
            ..Atmosphere::default()
        }
    );
}

#[test]
fn deserialization_refuses_an_atmosphere_the_medium_rejects() {
    let error =
        serde_json::from_str::<Atmosphere>(r#"{"thickness": 0.0}"#).expect_err("a zero thickness must not load");
    assert!(error.to_string().contains("Atmosphere thickness must be"));
}

#[test]
fn validation_rejects_non_finite_derived_media() {
    for atmosphere in [
        Atmosphere {
            mie: Vector3::splat(f32::MAX),
            haze: 2.0,
            ..Atmosphere::default()
        },
        Atmosphere {
            rayleigh: Vector3::splat(f32::MAX),
            mie: Vector3::splat(f32::MAX),
            ..Atmosphere::default()
        },
        Atmosphere {
            planet_radius: 6360.0,
            thickness: f32::MIN_POSITIVE,
            ..Atmosphere::default()
        },
        Atmosphere {
            planet_radius: f32::MAX / 2.0,
            thickness: f32::MAX / 4.0,
            ..Atmosphere::default()
        },
    ] {
        assert!(atmosphere.validate().is_err(), "accepted {atmosphere:?}");
        let serialized = serde_json::to_string(&atmosphere).unwrap();
        assert!(serde_json::from_str::<Atmosphere>(&serialized).is_err());
    }
}

#[test]
fn altitude_keeps_finite_world_coordinates_finite() {
    let atmosphere = Atmosphere {
        sea_level: -f32::MAX,
        ..Atmosphere::default()
    };
    assert!(atmosphere.altitude(f32::MAX).is_finite());
}

#[test]
fn validation_rejects_overflowing_rayleigh_and_aerosol_sum() {
    for atmosphere in [
        Atmosphere {
            rayleigh: Vector3::splat(f32::MAX * 0.6),
            mie: Vector3::splat(f32::MAX * 0.6),
            haze: 1.0,
            ozone: Vector3::ZERO,
            ..Atmosphere::default()
        },
        Atmosphere {
            rayleigh: Vector3::ZERO,
            mie: Vector3::splat(f32::MAX * 0.95),
            haze: 1.0,
            ozone: Vector3::ZERO,
            ..Atmosphere::default()
        },
    ] {
        let error = atmosphere
            .validate()
            .expect_err("derived extinction overflows to infinity");
        assert_eq!(error.field, "haze");
    }
}
