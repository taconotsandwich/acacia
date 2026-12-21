use super::*;
use acacia_environment::VolumetricFog;
use acacia_environment_ffi::{FfiVolumetricFog, acacia_environment_fog_get, acacia_environment_fog_set};

fn get_fog(entity: Entity) -> FfiVolumetricFog {
    let mut value = FfiVolumetricFog {
        anisotropy: 1.0,
        ..FfiVolumetricFog::from(&VolumetricFog::default())
    };
    assert_eq!(
        acacia_environment_fog_get(entity.into(), Out::from(&mut value)),
        StatusCode::Ok
    );
    value
}

#[test]
fn fog_ffi_round_trips_validates_atomically_and_defers_writes() {
    let mut world = World::new();
    world.register_component::<VolumetricFog>("VolumetricFog");
    let entity = world.spawn();
    world.insert(entity, VolumetricFog::default());
    let authored = enter_world(&mut world, |scope| {
        let initial = get_fog(entity);
        let authored = FfiVolumetricFog {
            anisotropy: 0.6,
            density: 0.15,
            ..initial
        };
        enter_deferred();
        begin_script_overlay();
        assert_eq!(
            acacia_environment_fog_set(entity.into(), Some(&authored)),
            StatusCode::Ok
        );
        assert_eq!(get_fog(entity), authored);
        scope.with_mut(|world| {
            assert_eq!(
                *world.get_component::<VolumetricFog>(entity).unwrap(),
                VolumetricFog::default()
            );
        });
        let invalid = FfiVolumetricFog {
            anisotropy: 1.0,
            ..authored
        };
        assert_eq!(
            acacia_environment_fog_set(entity.into(), Some(&invalid)),
            StatusCode::InvalidArgument
        );
        assert_eq!(get_fog(entity), authored);
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        assert_eq!(get_fog(entity), authored);
        authored
    })
    .expect("no world is bound");
    assert_eq!(
        *world.get_component::<VolumetricFog>(entity).unwrap(),
        VolumetricFog::from(authored)
    );
}

#[test]
fn fog_rejects_nonfinite_coefficients_and_invalid_pointer_calls() {
    for value in [-0.1, f32::NAN, f32::INFINITY] {
        for field in 0..3 {
            let mut fog = VolumetricFog::default();
            match field {
                0 => fog.set_density(value),
                1 => fog.set_scattering(value),
                _ => fog.set_absorption(value),
            }
            assert!(acacia_environment::engine::validate_volumetric_fog(&fog).is_err());
        }
    }
    for value in [-1.0, 1.0, f32::NAN, f32::INFINITY] {
        assert!(
            acacia_environment::engine::validate_volumetric_fog(&VolumetricFog::default().with_anisotropy(value))
                .is_err()
        );
    }
    assert!(
        acacia_environment::engine::validate_volumetric_fog(
            &VolumetricFog::default()
                .with_density(f32::MAX)
                .with_scattering(f32::MAX)
        )
        .is_err()
    );
    assert_eq!(
        acacia_environment_fog_get(FfiEntity(1), Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_data: null pointer");
    assert_eq!(
        acacia_environment_fog_set(FfiEntity(1), None),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "data: null pointer");
}
