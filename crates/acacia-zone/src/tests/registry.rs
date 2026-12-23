use super::*;
use crate::engine::remove_zone_override;
use crate::{ZoneErrorCode, ZoneResolveMode};
use acacia_core::{SettingBlend, SettingBlock, SettingErrorCode, SettingSchema, SettingValue, SettingValueKind};

#[test]
fn registry_lists_fields_in_declaration_order_with_their_blend() {
    let registry = test_registry();
    let binding = binding::<Fog>(&registry);
    let fields: Vec<_> = binding
        .schema()
        .unwrap()
        .fields
        .iter()
        .map(|f| (f.name.as_str(), f.blend))
        .collect();
    assert_eq!(
        fields,
        [
            ("density", SettingBlend::Lerp),
            ("color", SettingBlend::Lerp),
            ("enabled", SettingBlend::Step)
        ]
    );
    assert_eq!(binding.resolve_mode(), ZoneResolveMode::Ordered);
}

#[test]
fn registration_is_atomic_and_bindings_expire_only_on_a_committed_change() {
    let registry = test_registry();
    let binding = binding::<Fog>(&registry);
    let batch = registry.begin_registration("zone-tests").unwrap();
    let pending = batch.register::<Fog>().unwrap();
    assert_eq!(pending.schema().unwrap_err().code, ZoneErrorCode::StaleBinding);
    assert!(binding.schema().is_ok());
    batch.abort();
    assert!(binding.schema().is_ok());
    let batch = registry.begin_registration("zone-tests").unwrap();
    let next = batch.register::<Fog>().unwrap();
    batch.commit().unwrap();
    assert_eq!(binding.schema().unwrap_err().code, ZoneErrorCode::StaleBinding);
    assert!(next.schema().is_ok());
    registry.unregister("absent").unwrap();
    assert!(next.schema().is_ok());
    assert_eq!(registry.schemas().len(), 1);
}

#[test]
fn two_owners_cannot_share_a_type_name() {
    let registry = test_registry();
    let before = registry.schemas();
    let batch = registry.begin_registration("another-owner").unwrap();
    batch.register::<Fog>().unwrap();
    assert_eq!(batch.commit().unwrap_err().code, ZoneErrorCode::SchemaConflict);
    assert_eq!(registry.schemas(), before);
    assert!(binding::<Fog>(&registry).schema().is_ok());
}

#[test]
fn registration_rejects_an_invalid_schema_and_registers_nothing() {
    let registry = ZoneOverrideRegistry::default();
    let mut schema = Fog::schema();
    schema.fields[0].value_kind = SettingValueKind::NameReference;
    schema.fields[0].blend = SettingBlend::Step;
    schema.fields[0].default_value = SettingValue::NameReference(String::new());
    let batch = registry.begin_registration("invalid").unwrap();
    assert_eq!(
        batch
            .register_schema(schema, ZoneResolveMode::Ordered)
            .err()
            .unwrap()
            .code,
        ZoneErrorCode::InvalidSchema
    );
    assert!(registry.schemas().is_empty());
}

#[test]
fn a_registered_type_carries_its_resolve_mode_beside_its_schema() {
    let registry = ZoneOverrideRegistry::default();
    let batch = registry.begin_registration("modes").unwrap();
    let ordered = batch.register::<Fog>().unwrap();
    let swapped = batch
        .register_schema(
            SettingSchema {
                type_name: "acacia.zone.tests.Swapped".into(),
                fields: Wind::schema().fields,
            },
            ZoneResolveMode::Normalized,
        )
        .unwrap();
    batch.commit().unwrap();
    assert_eq!(ordered.resolve_mode(), ZoneResolveMode::Ordered);
    assert_eq!(swapped.resolve_mode(), ZoneResolveMode::Normalized);
    let listed: Vec<_> = registry.schemas().into_iter().map(|(s, m)| (s.type_name, m)).collect();
    assert!(listed.contains(&("acacia.zone.tests.Swapped".to_owned(), ZoneResolveMode::Normalized)));
}

#[test]
fn profile_replacement_copy_and_atomic_field_edits() {
    let registry = test_registry();
    let fog_type = binding::<Fog>(&registry);
    let wind_type = binding::<Wind>(&registry);
    let mut profile = ZoneProfile::default();
    insert_zone_override(&mut profile, &fog_type, fog(0.25)).unwrap();
    insert_zone_override(&mut profile, &fog_type, fog(0.75)).unwrap();
    assert_eq!(profile.get(&fog_type).unwrap(), Some(fog(0.75)));
    assert_eq!(profile.get(&wind_type).unwrap(), None);
    assert_eq!(profile.type_names().collect::<Vec<_>>(), [Fog::schema().type_name]);
    let mut clone = profile.clone();
    assert!(remove_zone_override(&mut clone, &fog_type).unwrap());
    assert_eq!(profile.get(&fog_type).unwrap(), Some(fog(0.75)));
    assert_eq!(clone.get(&fog_type).unwrap(), None);
    let dynamic = registry.bind(&Fog::schema().type_name).unwrap();
    let mut block = SettingBlock::try_from(&dynamic).unwrap();
    let before = block.clone();
    assert_eq!(
        block
            .set("density", SettingOverride::set(SettingValue::F32(f32::NAN)))
            .unwrap_err()
            .code,
        SettingErrorCode::InvalidValue
    );
    assert_eq!(block, before);
}

#[test]
fn failed_reload_retains_every_profile_and_the_committed_epoch() {
    let registry = test_registry();
    let binding = binding::<Fog>(&registry);
    let first = profile_of(&binding, fog(0.25));
    let second = profile_of(&binding, fog(0.75));
    let before = registry.schemas();
    let batch = registry.begin_registration("zone-tests").unwrap();
    let mut changed = Fog::schema();
    changed.fields[0].value_kind = SettingValueKind::Bool;
    changed.fields[0].blend = SettingBlend::Step;
    changed.fields[0].default_value = SettingValue::Bool(false);
    batch.register_schema(changed, ZoneResolveMode::Ordered).unwrap();
    batch.register::<Wind>().unwrap();
    assert_eq!(batch.commit().unwrap_err().code, ZoneErrorCode::InvalidValue);
    assert_eq!(registry.schemas(), before);
    assert_eq!(first.get(&binding).unwrap(), Some(fog(0.25)));
    assert_eq!(second.get(&binding).unwrap(), Some(fog(0.75)));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SampleEnum {
    #[default]
    Off = 0,
    High = 2,
}

impl From<SampleEnum> for i32 {
    fn from(value: SampleEnum) -> Self {
        value as i32
    }
}

impl TryFrom<i32> for SampleEnum {
    type Error = ();
    fn try_from(value: i32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Off),
            2 => Ok(Self::High),
            _ => Err(()),
        }
    }
}

fn sample_enum_values() -> Vec<acacia_core::SettingEnumValue> {
    vec![
        acacia_core::SettingEnumValue::new("Off", 0),
        acacia_core::SettingEnumValue::new("High", 2),
    ]
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.DerivedKinds", resolve_mode = Ordered)]
struct DerivedKinds {
    #[zone_field(blend = Lerp)]
    tint: SettingOverride<acacia_core::Color>,
    #[zone_field(blend = Step, enum_values = sample_enum_values())]
    mode_i32: SettingOverride<i32>,
    #[zone_field(blend = Step, enum_values = sample_enum_values())]
    mode_custom: SettingOverride<SampleEnum>,
    #[zone_field(blend = Step, asset_type = "acacia.test.Asset")]
    target_asset: SettingOverride<AssetId>,
    #[zone_field(blend = Step, name_scope = "anchor")]
    target_name: SettingOverride<String>,
}

#[test]
fn derive_infers_color_enum_and_reference_kinds_without_kind_selector() {
    let schema = DerivedKinds::schema();
    let kinds: Vec<_> = schema.fields.iter().map(|f| (f.name.as_str(), f.value_kind)).collect();
    assert_eq!(
        kinds,
        [
            ("tint", SettingValueKind::Color),
            ("mode_i32", SettingValueKind::Enum),
            ("mode_custom", SettingValueKind::Enum),
            ("target_asset", SettingValueKind::AssetReference),
            ("target_name", SettingValueKind::NameReference),
        ]
    );
    let registry = ZoneOverrideRegistry::new_runtime();
    let batch = registry.begin_registration("derived-tests").unwrap();
    let binding = batch.register::<DerivedKinds>().unwrap();
    batch.commit().unwrap();

    let asset = AssetId::new();
    let value = DerivedKinds {
        tint: SettingOverride::set(acacia_core::Color::new(0.25, 0.5, 0.75, 0.8)),
        mode_i32: SettingOverride::set(2),
        mode_custom: SettingOverride::set(SampleEnum::High),
        target_asset: SettingOverride::set(asset),
        target_name: SettingOverride::set("spawn".to_owned()),
    };
    let profile = profile_of(&binding, value.clone());
    let decoded = ZoneProfile::decode_bytes(&encode_zone_profile(&profile).unwrap(), &registry).unwrap();
    assert_eq!(decoded.get(&binding).unwrap(), Some(value));

    let bad = DerivedKinds {
        tint: SettingOverride::set(acacia_core::Color::new(1.2, 0.0, 0.0, 1.0)),
        ..Default::default()
    };
    assert_eq!(
        insert_zone_override(&mut ZoneProfile::default(), &binding, bad)
            .unwrap_err()
            .code,
        ZoneErrorCode::InvalidValue
    );

    let dynamic = registry.bind(&DerivedKinds::schema().type_name).unwrap();
    let mut block = SettingBlock::try_from(&dynamic).unwrap();
    assert_eq!(
        block
            .set(
                "tint",
                SettingOverride::set(SettingValue::Color(acacia_core::Color::new(f32::NAN, 0.0, 0.0, 1.0)))
            )
            .unwrap_err()
            .code,
        SettingErrorCode::InvalidValue
    );
    assert_eq!(
        block
            .set("mode_custom", SettingOverride::set(SettingValue::Enum(99)))
            .unwrap_err()
            .code,
        SettingErrorCode::InvalidValue
    );
}

/// An override type a script declares through the script module's derive.
#[derive(Debug, Clone, PartialEq, Default, crate::script::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.ScriptRain", resolve_mode = Ordered)]
struct ScriptRain {
    #[zone_field(blend = Lerp)]
    rate: SettingOverride<f32>,
}

#[test]
fn a_script_binds_its_declared_override_type_through_the_registry_resource() {
    let mut world = World::new();
    crate::engine::install_zones(&mut world);
    let registry = world.resource::<ZoneOverrideRegistry>();
    let error = registry
        .register::<ScriptRain>()
        .err()
        .expect("nobody registered the type yet");
    assert_eq!(error.code, crate::ZoneErrorCode::UnknownType);

    let batch = crate::engine::begin_zone_registration(&registry, "native:rust").unwrap();
    batch.register::<ScriptRain>().unwrap();
    batch.commit().unwrap();

    let binding = registry.register::<ScriptRain>().unwrap();
    assert_eq!(binding.schema().unwrap(), &ScriptRain::schema());
    assert_eq!(binding.resolve_mode(), ZoneResolveMode::Ordered);
    assert_eq!(
        crate::engine::zone_schemas(&registry)
            .iter()
            .filter(|(schema, _)| schema.type_name == "acacia.zone.tests.ScriptRain")
            .count(),
        1
    );
}
