use core::f32::consts::{FRAC_PI_2, PI};

use acacia_core::engine::ToScript;
use glam::Vec2;

use super::*;

fn lake(footprint: Vec2) -> WaterSurface {
    WaterSurface {
        kind: WaterKind::Lake,
        footprint: footprint.to_script(),
        ..WaterSurface::default()
    }
}

#[test]
fn the_default_surface_is_a_valid_open_sea() {
    let surface = WaterSurface::default();
    assert!(surface.validate_fields().is_ok());
    assert_eq!(surface.kind, WaterKind::Ocean);
    assert_eq!(surface.effective_fetch(), surface.fetch);
    assert!(surface.wave_spectrum().height_variance(0.0, f32::INFINITY) > 0.0);
}

#[test]
fn the_wind_direction_is_measured_from_x_towards_z() {
    let towards = |radians: f32| {
        WaterSurface {
            wind_direction: radians,
            ..WaterSurface::default()
        }
        .wind_vector()
    };
    assert!((towards(0.0) - Vec2::X).length() < 1.0e-6);
    assert!((towards(FRAC_PI_2) - Vec2::Y).length() < 1.0e-6);
    assert!((towards(-PI) + Vec2::X).length() < 1.0e-6);
}

#[test]
fn a_lake_raises_only_the_waves_its_longest_side_lets_the_wind_raise() {
    let small = lake(Vec2::new(300.0, 800.0));
    assert_eq!(small.effective_fetch(), 800.0);

    let ocean = WaterSurface::default();
    let open = ocean.wave_spectrum().height_variance(0.0, f32::INFINITY);
    let enclosed = small.wave_spectrum().height_variance(0.0, f32::INFINITY);
    assert!(enclosed < 0.5 * open, "{enclosed} against {open}");

    let wide = lake(Vec2::splat(1.0e6));
    assert_eq!(wide.effective_fetch(), wide.fetch);
}

#[test]
fn a_lake_covers_its_footprint_and_an_ocean_everything() {
    let water = lake(Vec2::new(40.0, 10.0));
    assert!(water.covers(Vec2::ZERO));
    assert!(water.covers(Vec2::new(20.0, -5.0)));
    assert!(!water.covers(Vec2::new(20.5, 0.0)));
    assert!(!water.covers(Vec2::new(0.0, 5.5)));

    let ocean = WaterSurface::default();
    assert!(ocean.covers(Vec2::new(-1.0e6, 3.0e5)));
}

#[test]
fn only_the_wind_the_fetch_and_the_draw_change_the_waves() {
    let surface = WaterSurface::default();
    let optics = WaterSurface {
        absorption: Vector3::splat(1.0),
        scattering: Vector3::splat(0.5),
        footprint: Vector2::splat(7.0),
        ..surface.clone()
    };
    assert!(surface.raises_the_same_waves_as(&optics));

    let changes = [
        WaterSurface {
            wind_speed: 9.0,
            ..surface.clone()
        },
        WaterSurface {
            wind_direction: 10.0,
            ..surface.clone()
        },
        WaterSurface {
            fetch: 5_000.0,
            ..surface.clone()
        },
        WaterSurface {
            choppiness: 0.5,
            ..surface.clone()
        },
        WaterSurface {
            seed: 1,
            ..surface.clone()
        },
        lake(Vec2::splat(200.0)),
    ];
    for changed in changes {
        assert!(!surface.raises_the_same_waves_as(&changed), "{changed:?}");
    }
}

#[test]
fn validation_names_the_first_field_out_of_range() {
    let base = WaterSurface::default;
    let cases: [(&str, WaterSurface); 8] = [
        (
            "wind_speed",
            WaterSurface {
                wind_speed: -1.0,
                ..base()
            },
        ),
        (
            "choppiness",
            WaterSurface {
                choppiness: f32::NAN,
                ..base()
            },
        ),
        (
            "wind_direction",
            WaterSurface {
                wind_direction: f32::INFINITY,
                ..base()
            },
        ),
        ("fetch", WaterSurface { fetch: 0.0, ..base() }),
        (
            "absorption",
            WaterSurface {
                absorption: Vector3::new(0.1, -0.1, 0.1),
                ..base()
            },
        ),
        (
            "scattering",
            WaterSurface {
                scattering: Vector3::new(0.0, 0.0, f32::NAN),
                ..base()
            },
        ),
        (
            "footprint",
            WaterSurface {
                footprint: Vector2::new(10.0, 0.0),
                ..base()
            },
        ),
        (
            "footprint",
            WaterSurface {
                footprint: Vector2::new(f32::INFINITY, 10.0),
                ..base()
            },
        ),
    ];

    for (field, surface) in cases {
        let error = surface.validate_fields().expect_err(field);
        assert_eq!(error.field, field);
        assert!(error.to_string().starts_with(&format!("WaterSurface {field} must be")));
    }
}

#[test]
fn the_kind_keeps_its_index_on_the_scripting_surface() {
    for kind in [WaterKind::Ocean, WaterKind::Lake] {
        assert_eq!(
            crate::engine::water_kind_from_index(crate::engine::water_kind_index(kind)),
            Some(kind)
        );
    }
    assert_eq!(crate::engine::water_kind_from_index(2), None);
}

#[test]
fn serialized_surfaces_round_trip_and_fill_missing_fields_with_defaults() {
    let surface = WaterSurface {
        seed: 42,
        footprint: Vector2::new(30.0, 60.0),
        ..lake(Vec2::ONE)
    };
    let json = serde_json::to_string(&surface).unwrap();
    assert!(json.contains(r#""kind":"lake""#), "{json}");
    assert_eq!(serde_json::from_str::<WaterSurface>(&json).unwrap(), surface);

    let sparse: WaterSurface = serde_json::from_str(r#"{"wind_speed": 3.0}"#).unwrap();
    assert_eq!(
        sparse,
        WaterSurface {
            wind_speed: 3.0,
            ..WaterSurface::default()
        }
    );
}

#[test]
fn deserialization_refuses_a_surface_the_waves_reject() {
    let error = serde_json::from_str::<WaterSurface>(r#"{"fetch": -5.0}"#).expect_err("a negative fetch must not load");
    assert!(error.to_string().contains("WaterSurface fetch must be"));
}

#[test]
fn a_refused_setter_names_the_field_and_keeps_the_value() {
    use acacia_core::Vector2;

    let mut surface = crate::WaterSurface::default();
    let before = surface.clone();
    let refusals = [
        (surface.set_wind_speed(-1.0), "wind_speed"),
        (surface.set_wind_direction(f32::NAN), "wind_direction"),
        (surface.set_fetch(f32::INFINITY), "fetch"),
        (surface.set_choppiness(-0.5), "choppiness"),
        (surface.set_footprint(Vector2::new(-1.0, 1.0)), "footprint"),
    ];
    for (refusal, field) in refusals {
        assert_eq!(refusal.map_err(|error| error.field), Err(field));
    }
    assert_eq!(surface, before);
    assert_eq!(
        surface
            .with_wind_direction(core::f32::consts::FRAC_PI_2)
            .map(|surface| surface.wind_direction()),
        Ok(core::f32::consts::FRAC_PI_2)
    );
}
