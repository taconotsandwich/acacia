//! What a zone does with an override value its type cannot take.

use std::sync::{Arc, Mutex};

use acacia_binary::{Value, binary_value};
use acacia_core::{SettingRange, SettingValue};
use tracing_subscriber::layer::SubscriberExt;

use super::*;
use crate::ZoneErrorCode;

/// A pair that needs its low end at most at its high end, and a field that
/// has nothing to do with it.
#[derive(Debug, Clone, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Span", resolve_mode = Ordered, conflicts = Span::conflicting_fields)]
struct Span {
    #[zone_field(blend = Lerp)]
    low: SettingOverride<f32>,
    #[zone_field(blend = Lerp)]
    high: SettingOverride<f32>,
    #[zone_field(blend = Lerp, range = SettingRange { min: Some(0.0), max: Some(1.0) })]
    gain: SettingOverride<f32>,
}

/// [`Span`] with normalized weights.
#[derive(Debug, Clone, PartialEq, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.Mix", resolve_mode = Normalized, conflicts = Mix::conflicting_fields)]
struct Mix {
    #[zone_field(blend = Lerp)]
    low: SettingOverride<f32>,
    #[zone_field(blend = Lerp)]
    high: SettingOverride<f32>,
}

fn reversed(low: f32, high: f32) -> &'static [&'static str] {
    if low > high { &["low", "high"] } else { &[] }
}

impl Span {
    fn conflicting_fields(&self) -> &'static [&'static str] {
        reversed(self.low.value, self.high.value)
    }
}

impl Mix {
    fn conflicting_fields(&self) -> &'static [&'static str] {
        reversed(self.low.value, self.high.value)
    }
}

impl Default for Span {
    fn default() -> Self {
        Self {
            low: SettingOverride::inherit(0.0),
            high: SettingOverride::inherit(10.0),
            gain: SettingOverride::inherit(0.5),
        }
    }
}

impl Default for Mix {
    fn default() -> Self {
        Self {
            low: SettingOverride::inherit(0.0),
            high: SettingOverride::inherit(10.0),
        }
    }
}

fn values(span: &Span) -> [f32; 3] {
    [span.low.value, span.high.value, span.gain.value]
}

struct Fixture {
    world: World,
    registry: ZoneOverrideRegistry,
    span: ZoneType<Span>,
    mix: ZoneType<Mix>,
}

impl Fixture {
    fn new() -> Self {
        let world = world();
        let registry = world.resource::<ZoneOverrideRegistry>().clone();
        let batch = registry.begin_registration("bad-values").unwrap();
        let span = batch.register::<Span>().unwrap();
        let mix = batch.register::<Mix>().unwrap();
        batch.commit().unwrap();
        Self {
            world,
            registry,
            span,
            mix,
        }
    }

    /// The profile whose `Span` block sets `fields` as a file holds them.
    fn saved(&self, fields: &[(&str, Value)]) -> ZoneProfile {
        ZoneProfile::decode_bytes(&document(fields), &self.registry).unwrap()
    }

    fn global(&mut self, profile: ZoneProfile, priority: i32, weight: f32) -> Entity {
        let entity = self.world.spawn();
        let zone = Zone3D {
            profile: loaded(profile),
            priority,
            weight,
            ..Zone3D::default()
        };
        self.world.add_component(entity, zone);
        entity
    }

    fn resolve<T: ZoneOverride>(&mut self, binding: &ZoneType<T>) -> T {
        prepare_zones(&mut self.world);
        evaluate_zones_3d(&self.world, Vec3::ZERO, ZoneLayerMask::ALL, binding, T::default()).unwrap()
    }

    fn span(&mut self) -> [f32; 3] {
        let binding = self.span.clone();
        values(&self.resolve(&binding))
    }
}

fn document(fields: &[(&str, Value)]) -> Vec<u8> {
    let fields = fields.iter().map(|(name, value)| {
        Value::Table(acacia_binary::Table::from([
            ("name".into(), Value::String((*name).into())),
            ("overrides".into(), Value::Boolean(true)),
            ("value".into(), value.clone()),
        ]))
    });
    let block = Value::Table(acacia_binary::Table::from([
        ("type_name".into(), Value::String("acacia.zone.tests.Span".into())),
        ("fields".into(), Value::Array(fields.collect())),
    ]));
    let document = Value::Table(acacia_binary::Table::from([
        ("type".into(), Value::String("acacia.zone.zoneprofile".into())),
        ("overrides".into(), Value::Array(vec![block])),
    ]));
    binary_value::encode(&document).unwrap()
}

fn set(low: f32, high: f32) -> Span {
    Span {
        low: SettingOverride::set(low),
        high: SettingOverride::set(high),
        ..Span::default()
    }
}

#[derive(Clone, Default)]
struct Warnings(Arc<Mutex<Vec<String>>>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Warnings {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        struct Text(String);
        impl tracing::field::Visit for Text {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.0.push_str(&format!("{}={value:?} ", field.name()));
            }
        }
        if *event.metadata().level() == tracing::Level::WARN {
            let mut text = Text(String::new());
            event.record(&mut text);
            self.0.lock().unwrap().push(text.0);
        }
    }
}

fn warnings(action: impl FnOnce()) -> Vec<String> {
    let warnings = Warnings::default();
    let subscriber = tracing_subscriber::registry().with(warnings.clone());
    acacia_tracing_test_support::with_subscriber(subscriber, action);
    let warnings = warnings.0.lock().unwrap();
    warnings.clone()
}

#[test]
fn a_value_its_type_cannot_take_leaves_the_rest_of_the_zone_applying() {
    for bad in [
        Value::Float(2.0),
        Value::Float(-0.5),
        Value::Float(f64::NAN),
        Value::String("loud".into()),
    ] {
        let mut fixture = Fixture::new();
        let profile = fixture.saved(&[("low", Value::Float(4.0)), ("gain", bad.clone())]);
        let held = profile.get(&fixture.span).unwrap().unwrap();
        assert_eq!(held.low, SettingOverride::set(4.0));
        assert_eq!(held.gain, SettingOverride::inherit(0.5));
        let error = profile.validate().unwrap_err();
        assert_eq!(error.code, ZoneErrorCode::InvalidValue);
        assert_eq!(error.type_name.as_deref(), Some("acacia.zone.tests.Span"));
        assert_eq!(error.field.as_deref(), Some("gain"));
        fixture.global(profile, 0, 1.0);
        assert_eq!(fixture.span(), [4.0, 10.0, 0.5], "{bad:?}");
    }
}

#[test]
fn a_reversed_pair_drops_both_values_and_nothing_else() {
    let mut fixture = Fixture::new();
    let fields = [
        ("low", Value::Float(8.0)),
        ("high", Value::Float(2.0)),
        ("gain", Value::Float(1.0)),
    ];
    let profile = fixture.saved(&fields);
    assert_eq!(profile.validate().unwrap_err().code, ZoneErrorCode::InvalidValue);
    fixture.global(profile, 0, 1.0);
    assert_eq!(fixture.span(), [0.0, 10.0, 1.0]);
}

#[test]
fn a_faint_zone_does_not_blend_a_reversed_pair_in() {
    let mut fixture = Fixture::new();
    let profile = fixture.saved(&[("low", Value::Float(8.0)), ("high", Value::Float(2.0))]);
    fixture.global(profile, 0, 0.25);
    assert_eq!(fixture.span(), [0.0, 10.0, 0.5]);
}

#[test]
fn a_value_that_conflicts_with_the_values_under_the_zone_is_dropped() {
    let mut fixture = Fixture::new();
    fixture.global(profile_of(&fixture.span, set(1.0, 5.0)), 0, 1.0);
    let alone = Span {
        low: SettingOverride::set(8.0),
        gain: SettingOverride::set(1.0),
        ..Span::default()
    };
    fixture.global(profile_of(&fixture.span, alone), 1, 1.0);
    assert_eq!(fixture.span(), [1.0, 5.0, 1.0]);
    fixture.global(profile_of(&fixture.span, set(2.0, 3.0)), 2, 1.0);
    assert_eq!(fixture.span(), [2.0, 3.0, 1.0]);
}

#[test]
fn the_rule_reaches_bindings_by_name_and_filtered_queries() {
    let mut fixture = Fixture::new();
    let alone = Span {
        low: SettingOverride::set(20.0),
        gain: SettingOverride::set(1.0),
        ..Span::default()
    };
    fixture.global(profile_of(&fixture.span, alone), 0, 1.0);
    prepare_zones(&mut fixture.world);
    let query = query_zones_3d(&fixture.world, Vec3::ZERO, ZoneLayerMask::ALL).unwrap();
    let every = |_: &Span| true;
    let resolved = query.resolve(&fixture.span, Span::default(), Some(&every)).unwrap();
    assert_eq!(values(&resolved), [0.0, 10.0, 1.0]);
    let by_name = fixture.registry.bind("acacia.zone.tests.Span").unwrap();
    let block = query
        .resolve(&by_name, Span::default().encode_fields().unwrap(), None)
        .unwrap();
    assert_eq!(block.get("low").unwrap().value, SettingValue::Float(0.0));
    assert_eq!(block.get("gain").unwrap().value, SettingValue::Float(1.0));
}

#[test]
fn normalized_zones_follow_the_same_rule() {
    let mut fixture = Fixture::new();
    let low = Mix {
        low: SettingOverride::set(20.0),
        ..Mix::default()
    };
    fixture.global(profile_of(&fixture.mix, low), 0, 1.0);
    let binding = fixture.mix.clone();
    let resolved = fixture.resolve(&binding);
    assert_eq!([resolved.low.value, resolved.high.value], [0.0, 10.0]);
}

#[test]
fn a_profile_refuses_a_reversed_pair_from_code() {
    let fixture = Fixture::new();
    let mut profile = ZoneProfile::default();
    for _ in 0..2 {
        let error = insert_zone_override(&mut profile, &fixture.span, set(8.0, 2.0)).unwrap_err();
        assert_eq!(error.code, ZoneErrorCode::InvalidValue);
        insert_zone_override(&mut profile, &fixture.span, set(2.0, 8.0)).unwrap();
    }
    assert_eq!(profile.get(&fixture.span).unwrap(), Some(set(2.0, 8.0)));
}

#[test]
fn replacing_or_removing_a_block_forgets_its_bad_value() {
    let fixture = Fixture::new();
    let bad = [("gain", Value::Float(7.0))];
    let mut replaced = fixture.saved(&bad);
    insert_zone_override(&mut replaced, &fixture.span, set(2.0, 8.0)).unwrap();
    replaced.validate().unwrap();
    let mut removed = fixture.saved(&bad);
    assert!(removed.remove(&fixture.span).unwrap());
    removed.validate().unwrap();
}

#[test]
fn each_dropped_value_warns_once_with_its_zone_and_value() {
    let mut named = Vec::new();
    let logged = warnings(|| {
        let mut fixture = Fixture::new();
        let profile = fixture.saved(&[("gain", Value::Float(7.5))]);
        let saved = fixture.global(profile, 0, 1.0);
        let alone = Span {
            low: SettingOverride::set(20.25),
            ..Span::default()
        };
        let conflicting = fixture.global(profile_of(&fixture.span, alone), 1, 1.0);
        named = vec![(saved, "gain", "7.5"), (conflicting, "low", "20.25")];
        for step in 0..3 {
            for entity in [saved, conflicting] {
                fixture.world.add_component(entity, transform(Vec3::splat(step as f32)));
                fixture
                    .world
                    .get_component_mut::<Zone3D>(entity)
                    .unwrap()
                    .set_priority(step);
            }
            fixture.span();
        }
    });
    assert_eq!(logged.len(), named.len(), "{logged:?}");
    for ((zone, field, value), text) in named.iter().zip(&logged) {
        assert!(text.contains(&format!("zone={zone:?}")), "{text}");
        assert!(text.contains(field) && text.contains(value), "{text}");
    }
}

#[test]
fn a_type_registered_after_its_profile_loaded_drops_the_bad_value() {
    let registry = ZoneOverrideRegistry::new_authoring();
    let bytes = document(&[("low", Value::Float(4.0)), ("gain", Value::Float(7.0))]);
    let profile = ZoneProfile::decode_bytes(&bytes, &registry).unwrap();
    let batch = registry.begin_registration("bad-values").unwrap();
    let span = batch.register::<Span>().unwrap();
    batch.commit().unwrap();
    let held = profile.get(&span).unwrap().unwrap();
    assert_eq!(held.low, SettingOverride::set(4.0));
    assert_eq!(held.gain, SettingOverride::inherit(0.5));
}
