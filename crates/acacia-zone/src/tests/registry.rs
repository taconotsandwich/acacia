use super::*;
use crate::{ZoneBlend, ZoneErrorCode, ZoneFieldBlock, ZoneFieldValue, ZoneResolveMode, ZoneValueKind};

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
            ("density", ZoneBlend::Lerp),
            ("color", ZoneBlend::Lerp),
            ("enabled", ZoneBlend::Step)
        ]
    );
    assert_eq!(binding.schema().unwrap().resolve_mode, ZoneResolveMode::Ordered);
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
fn schema_rejects_duplicate_fields_invalid_blends_and_missing_name_scopes() {
    let registry = ZoneOverrideRegistry::default();
    let mut schema = Fog::schema();
    schema.fields.push(schema.fields[0].clone());
    assert_eq!(schema.validate().unwrap_err().code, ZoneErrorCode::InvalidSchema);
    let mut schema = Fog::schema();
    schema.fields[2].blend = ZoneBlend::Lerp;
    assert_eq!(schema.validate().unwrap_err().code, ZoneErrorCode::InvalidSchema);
    let mut schema = Fog::schema();
    schema.fields[0].value_kind = ZoneValueKind::NameReference;
    schema.fields[0].blend = ZoneBlend::Step;
    schema.fields[0].default_value = ZoneFieldValue::NameReference(String::new());
    let batch = registry.begin_registration("invalid").unwrap();
    assert_eq!(
        batch.register_schema(schema).err().unwrap().code,
        ZoneErrorCode::InvalidSchema
    );
    assert!(registry.schemas().is_empty());
}

#[test]
fn profile_replacement_copy_and_atomic_field_edits() {
    let registry = test_registry();
    let fog_type = binding::<Fog>(&registry);
    let wind_type = binding::<Wind>(&registry);
    let profile = ZoneProfile::new()
        .with(&fog_type, fog(0.25))
        .unwrap()
        .with(&fog_type, fog(0.75))
        .unwrap();
    assert_eq!(profile.get(&fog_type).unwrap(), Some(fog(0.75)));
    assert_eq!(profile.get(&wind_type).unwrap(), None);
    assert_eq!(profile.type_names().collect::<Vec<_>>(), [Fog::schema().type_name]);
    let mut clone = profile.clone();
    assert!(clone.remove(&fog_type).unwrap());
    assert_eq!(profile.get(&fog_type).unwrap(), Some(fog(0.75)));
    assert_eq!(clone.get(&fog_type).unwrap(), None);
    let dynamic = registry.bind(&Fog::schema().type_name).unwrap();
    let mut block = ZoneFieldBlock::new(&dynamic).unwrap();
    let before = block.clone();
    assert_eq!(
        block
            .set("density", ZoneValue::set(ZoneFieldValue::F32(f32::NAN)))
            .unwrap_err()
            .code,
        ZoneErrorCode::InvalidValue
    );
    assert_eq!(block, before);
}

#[test]
fn failed_reload_retains_every_profile_and_the_committed_epoch() {
    let registry = test_registry();
    let binding = binding::<Fog>(&registry);
    let first = ZoneProfile::new().with(&binding, fog(0.25)).unwrap();
    let second = ZoneProfile::new().with(&binding, fog(0.75)).unwrap();
    let before = registry.schemas();
    let batch = registry.begin_registration("zone-tests").unwrap();
    let mut changed = Fog::schema();
    changed.fields[0].value_kind = ZoneValueKind::Bool;
    changed.fields[0].blend = ZoneBlend::Step;
    changed.fields[0].default_value = ZoneFieldValue::Bool(false);
    batch.register_schema(changed).unwrap();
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

fn sample_enum_values() -> Vec<crate::ZoneEnumValue> {
    vec![
        crate::ZoneEnumValue::new("Off", 0),
        crate::ZoneEnumValue::new("High", 2),
    ]
}

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.DerivedKinds", resolve_mode = Ordered)]
struct DerivedKinds {
    #[zone_field(blend = Lerp)]
    tint: ZoneValue<acacia_core::Color>,
    #[zone_field(blend = Step, enum_values = sample_enum_values())]
    mode_i32: ZoneValue<i32>,
    #[zone_field(blend = Step, enum_values = sample_enum_values())]
    mode_custom: ZoneValue<SampleEnum>,
    #[zone_field(blend = Step, asset_type = "acacia.test.Asset")]
    target_asset: ZoneValue<AssetId>,
    #[zone_field(blend = Step, name_scope = "anchor")]
    target_name: ZoneValue<String>,
}

#[test]
fn derive_infers_color_enum_and_reference_kinds_without_kind_selector() {
    let schema = DerivedKinds::schema();
    let kinds: Vec<_> = schema.fields.iter().map(|f| (f.name.as_str(), f.value_kind)).collect();
    assert_eq!(
        kinds,
        [
            ("tint", ZoneValueKind::Color),
            ("mode_i32", ZoneValueKind::Enum),
            ("mode_custom", ZoneValueKind::Enum),
            ("target_asset", ZoneValueKind::AssetReference),
            ("target_name", ZoneValueKind::NameReference),
        ]
    );
    let registry = ZoneOverrideRegistry::new_runtime();
    let batch = registry.begin_registration("derived-tests").unwrap();
    let binding = batch.register::<DerivedKinds>().unwrap();
    batch.commit().unwrap();

    let asset = AssetId::new();
    let value = DerivedKinds {
        tint: ZoneValue::set(acacia_core::Color::new(0.25, 0.5, 0.75, 0.8)),
        mode_i32: ZoneValue::set(2),
        mode_custom: ZoneValue::set(SampleEnum::High),
        target_asset: ZoneValue::set(asset),
        target_name: ZoneValue::set("spawn".to_owned()),
    };
    let profile = ZoneProfile::new().with(&binding, value.clone()).unwrap();
    let decoded = ZoneProfile::decode(&profile.encode().unwrap(), &registry).unwrap();
    assert_eq!(decoded.get(&binding).unwrap(), Some(value));

    let bad = DerivedKinds {
        tint: ZoneValue::set(acacia_core::Color::new(1.2, 0.0, 0.0, 1.0)),
        ..Default::default()
    };
    assert_eq!(
        ZoneProfile::new().with(&binding, bad).unwrap_err().code,
        ZoneErrorCode::InvalidValue
    );

    let dynamic = registry.bind(&DerivedKinds::schema().type_name).unwrap();
    let mut block = ZoneFieldBlock::new(&dynamic).unwrap();
    assert_eq!(
        block
            .set(
                "tint",
                ZoneValue::set(ZoneFieldValue::Color(acacia_core::Color::new(f32::NAN, 0.0, 0.0, 1.0)))
            )
            .unwrap_err()
            .code,
        ZoneErrorCode::InvalidValue
    );
    assert_eq!(
        block
            .set("mode_custom", ZoneValue::set(ZoneFieldValue::Enum(99)))
            .unwrap_err()
            .code,
        ZoneErrorCode::InvalidValue
    );
}
