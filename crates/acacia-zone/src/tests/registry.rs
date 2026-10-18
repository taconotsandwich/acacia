use super::*;
use crate::{ZoneBlend, ZoneOverrideRegistry};

#[test]
fn registry_lists_parameters_in_declaration_order_with_their_blend() {
    let mut registry = ZoneOverrideRegistry::default();
    registry.register::<Fog>();

    let parameters: Vec<_> = registry.parameters::<Fog>().unwrap().iter().collect();
    assert_eq!(
        parameters,
        [
            ("density", ZoneBlend::Lerp),
            ("color", ZoneBlend::Lerp),
            ("enabled", ZoneBlend::Step),
        ]
    );
    assert!(registry.parameters::<Wind>().is_none());
}

#[test]
fn registering_a_type_again_replaces_it() {
    let mut registry = ZoneOverrideRegistry::default();
    registry.register::<Fog>();
    registry.register::<Fog>();

    assert_eq!(registry.type_names().collect::<Vec<_>>(), [Fog::TYPE_NAME]);
}

#[derive(Clone, Default)]
struct FogImpostor;

impl ZoneOverride for FogImpostor {
    const TYPE_NAME: &'static str = Fog::TYPE_NAME;

    fn parameters(_: &mut ZoneParameters<Self>) {}
}

#[test]
#[should_panic(expected = "already registered by another type")]
fn two_types_cannot_share_a_type_name() {
    let mut registry = ZoneOverrideRegistry::default();
    registry.register::<Fog>();
    registry.register::<FogImpostor>();
}

#[derive(Clone, Default)]
struct Doubled {
    value: ZoneValue<f32>,
}

impl ZoneOverride for Doubled {
    const TYPE_NAME: &'static str = "acacia.zone.tests.Doubled";

    fn parameters(parameters: &mut ZoneParameters<Self>) {
        parameters
            .lerp("value", |it| &it.value, |it| &mut it.value)
            .step("value", |it| &it.value, |it| &mut it.value);
    }
}

#[test]
#[should_panic(expected = "zone parameter 'value' is declared twice")]
fn a_parameter_name_is_declared_once() {
    ZoneOverrideRegistry::default().register::<Doubled>();
}

#[test]
fn a_profile_holds_one_override_per_type() {
    let profile = ZoneProfile::new().with(fog(0.25)).with(fog(0.75));

    assert_eq!(profile.get::<Fog>(), Some(&fog(0.75)));
    assert_eq!(profile.get::<Wind>(), None);
    assert_eq!(profile.type_names().collect::<Vec<_>>(), [Fog::TYPE_NAME]);
}
