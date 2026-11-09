use super::*;
use acacia_environment::ffi::{
    FfiVolumetricFog, acacia_environment_fog_get, acacia_environment_fog_set,
};
use acacia_environment::{VolumetricFog, register_fog_descriptor};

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
                0 => fog.density = value,
                1 => fog.scattering = value,
                _ => fog.absorption = value,
            }
            assert!(fog.validate().is_err());
        }
    }
    for value in [-1.0, 1.0, f32::NAN, f32::INFINITY] {
        assert!(
            VolumetricFog {
                anisotropy: value,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
    assert!(
        VolumetricFog {
            density: f32::MAX,
            scattering: f32::MAX,
            ..Default::default()
        }
        .validate()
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

#[test]
fn fog_scene_loading_validates_the_medium() {
    let authored = VolumetricFog {
        anisotropy: -0.7,
        density: 0.08,
        ..Default::default()
    };
    let mut registry = acacia_node::NodeComponentRegistry::new();
    register_fog_descriptor(&mut registry);
    let descriptor = registry.get_by_name("VolumetricFog").unwrap();
    let mut world = World::new();
    world.register_component::<VolumetricFog>("VolumetricFog");
    let entity = world.spawn();
    let data = acacia_binary::to_value(authored).unwrap();
    (descriptor.deserialize_fn)(&mut world, entity, &data).unwrap();
    assert_eq!(
        *world.get_component::<VolumetricFog>(entity).unwrap(),
        authored
    );
    for json in [
        r#"{"density":-1}"#,
        r#"{"anisotropy":1}"#,
        r#"{"absorption":-0.01}"#,
    ] {
        assert!(serde_json::from_str::<VolumetricFog>(json).is_err());
    }
    assert_eq!(
        serde_json::from_str::<VolumetricFog>("{}").unwrap(),
        VolumetricFog::default()
    );
}
