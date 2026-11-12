use acacia_core::AssetId;

use super::*;

const HEADER: &str = "type = \"acacia.material.diffusionprofile\"\n";

fn load(source: &str) -> Result<DiffusionProfile, AssetError> {
    let value = toml::from_str::<acacia_binary::Value>(source).expect("profile fixture parses");
    let bytes = acacia_binary::binary_value::encode(&value).unwrap();
    DiffusionProfileLoader.load(&bytes, &mut LoadContext::new(AssetId::new()))
}

fn skin() -> DiffusionProfile {
    DiffusionProfile {
        scatter_color: Vec3::new(1.0, 0.4, 0.25),
        scatter_distance: 0.004,
        transmission_tint: Vec3::new(0.9, 0.3, 0.2),
        ior: 1.33,
        thickness_range: Vec2::new(0.001, 0.01),
    }
}

/// The share of its light a Burley profile of distance `d` scatters
/// within `r`.
fn burley_cdf(r: f32, d: f32) -> f32 {
    1.0 - 0.25 * (-r / d).exp() - 0.75 * (-r / (3.0 * d)).exp()
}

#[test]
fn the_default_profile_is_valid() {
    assert_eq!(DiffusionProfile::default().validate(), Ok(()));
    assert_eq!(skin().validate(), Ok(()));
}

#[test]
fn boundary_values_and_a_non_scattering_channel_are_valid() {
    let profile = DiffusionProfile {
        scatter_color: Vec3::new(0.0, 0.5, 1.0),
        transmission_tint: Vec3::new(1.0, 0.0, 0.5),
        ior: 1.0,
        thickness_range: Vec2::ZERO,
        ..DiffusionProfile::default()
    };
    assert_eq!(profile.validate(), Ok(()));
    assert_eq!(
        DiffusionProfile {
            ior: 2.0,
            ..profile
        }
        .validate(),
        Ok(())
    );
    let gpu = GpuDiffusionProfile::from(&profile);
    assert_eq!(gpu.scatter[0], 0.0);
    assert!(gpu.scatter.iter().all(|value| value.is_finite()));
}

#[test]
fn every_field_out_of_range_is_refused() {
    let base = skin();
    for (field, profile) in [
        (
            "scatter_color",
            DiffusionProfile {
                scatter_color: Vec3::new(1.1, 0.5, 0.5),
                ..base
            },
        ),
        (
            "scatter_color",
            DiffusionProfile {
                scatter_color: Vec3::new(0.5, -0.1, 0.5),
                ..base
            },
        ),
        (
            "scatter_color",
            DiffusionProfile {
                scatter_color: Vec3::new(0.5, 0.5, f32::NAN),
                ..base
            },
        ),
        (
            "scatter_distance",
            DiffusionProfile {
                scatter_distance: 0.0,
                ..base
            },
        ),
        (
            "scatter_distance",
            DiffusionProfile {
                scatter_distance: f32::INFINITY,
                ..base
            },
        ),
        (
            "transmission_tint",
            DiffusionProfile {
                transmission_tint: Vec3::new(0.5, 2.0, 0.5),
                ..base
            },
        ),
        ("ior", DiffusionProfile { ior: 0.9, ..base }),
        ("ior", DiffusionProfile { ior: 2.1, ..base }),
        (
            "ior",
            DiffusionProfile {
                ior: f32::NAN,
                ..base
            },
        ),
        (
            "thickness_range",
            DiffusionProfile {
                thickness_range: Vec2::new(-0.001, 0.01),
                ..base
            },
        ),
        (
            "thickness_range",
            DiffusionProfile {
                thickness_range: Vec2::new(0.02, 0.01),
                ..base
            },
        ),
        (
            "thickness_range",
            DiffusionProfile {
                thickness_range: Vec2::new(0.0, f32::INFINITY),
                ..base
            },
        ),
    ] {
        let invalid = profile.validate().expect_err(field);
        assert_eq!(invalid.field, field);
        assert!(
            invalid.to_string().starts_with("diffusion profile "),
            "{invalid}"
        );
    }
}

#[test]
fn an_authored_profile_loads_field_for_field() {
    let source = format!(
        "{HEADER}scatter_color = [1.0, 0.4, 0.25]\nscatter_distance = 0.004\n\
         transmission_tint = [0.9, 0.3, 0.2]\nior = 1.33\nthickness_range = [0.001, 0.01]\n"
    );

    assert_eq!(load(&source).expect("the profile loads"), skin());
}

#[test]
fn a_missing_field_takes_its_default() {
    assert_eq!(load(HEADER).unwrap(), DiffusionProfile::default());

    let thin = load(&format!("{HEADER}scatter_distance = 0.002\n")).unwrap();
    assert_eq!(
        thin,
        DiffusionProfile {
            scatter_distance: 0.002,
            ..DiffusionProfile::default()
        }
    );
}

#[test]
fn an_authored_profile_out_of_range_does_not_load() {
    let error = load(&format!("{HEADER}ior = 2.5\n")).expect_err("ior 2.5 is refused");
    assert!(error.to_string().contains("ior"), "{error}");

    let error = load(&format!("{HEADER}thickness_range = [0.01, 0.001]\n"))
        .expect_err("a reversed thickness range is refused");
    assert!(error.to_string().contains("thickness_range"), "{error}");
}

#[test]
fn a_misspelt_field_does_not_load() {
    let error = load(&format!("{HEADER}scatter_colour = [1.0, 0.4, 0.25]\n"))
        .expect_err("an unknown field is refused");
    assert!(error.to_string().contains("scatter_colour"), "{error}");
}

#[test]
fn each_channel_scatters_its_share_of_the_distance() {
    let distances = skin().channel_distances();
    assert!(
        (distances - Vec3::new(0.004, 0.0016, 0.001))
            .abs()
            .max_element()
            < 1.0e-7
    );
}

#[test]
fn the_burley_radius_keeps_the_fraction_asked_for() {
    for d in [0.0005f32, 0.004, 0.03] {
        for fraction in [0.1f32, 0.5, 0.9, DIFFUSION_PROFILE_ENERGY] {
            let radius = burley_radius(fraction, d);
            assert!(radius > 0.0);
            let kept = burley_cdf(radius, d);
            assert!(
                (kept - fraction).abs() < 1.0e-4,
                "d {d}: {kept} is not {fraction}"
            );
        }
    }
}

#[test]
fn the_burley_radius_grows_with_the_distance_and_the_fraction() {
    let radius = burley_radius(DIFFUSION_PROFILE_ENERGY, 0.001);
    assert!((burley_radius(DIFFUSION_PROFILE_ENERGY, 0.002) - 2.0 * radius).abs() < 1.0e-6);
    assert!(burley_radius(0.5, 0.001) < radius);
    assert!(burley_radius(0.0, 0.001).abs() < 1.0e-12);
    assert_eq!(burley_radius(1.0, 0.001), f32::INFINITY);
}
