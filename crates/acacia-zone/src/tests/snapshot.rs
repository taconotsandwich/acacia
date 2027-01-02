use std::sync::{Arc, Mutex};

use acacia_core::{AssetId, Color, SettingOverride, SettingValue, Vector4};
use acacia_ecs::{Children, Parent, Transform3D, World, WorldTransform3D};
use acacia_loader::AssetServer;
use tracing_subscriber::Layer;
use tracing_subscriber::layer::SubscriberExt;

use super::*;
use crate::engine::{install_zones, prepare_zones, query_zones_3d};
use crate::{ZoneDimension, ZoneErrorCode, ZoneQuery, ZoneQueryBuffer};

#[derive(Debug, Clone, PartialEq, Default, acacia_derive::ZoneOverride)]
#[zone_override(type_name = "acacia.zone.tests.AudioMix", resolve_mode = Normalized)]
struct AudioMix {
    #[zone_field(blend = Lerp)]
    wet: SettingOverride<f32>,
    #[zone_field(blend = Step)]
    bus: SettingOverride<i32>,
    #[zone_field(blend = Lerp)]
    tint: SettingOverride<Color>,
}

#[derive(Default)]
struct WarningSink(Arc<Mutex<Vec<String>>>);

impl<S: tracing::Subscriber> Layer<S> for WarningSink {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: tracing_subscriber::layer::Context<'_, S>) {
        struct Msg(String);
        impl tracing::field::Visit for Msg {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        let mut msg = Msg(String::new());
        event.record(&mut msg);
        self.0.lock().unwrap().push(msg.0);
    }
}

fn normalized_world() -> (World, ZoneType<AudioMix>) {
    let world = world();
    let registry = world.resource::<ZoneOverrideRegistry>().clone();
    let batch = registry.begin_registration("norm-tests").unwrap();
    let mix = batch.register::<AudioMix>().unwrap();
    batch.commit().unwrap();
    (world, mix)
}

#[test]
fn zone_layer_mask_names_and_masks_follow_domain_2() {
    let mut world = World::new();
    let mut names = acacia_ecs::layers::ZoneLayerNames::default();
    names.set(1, "Environment");
    names.set(4, "Audio");
    world.insert_resource(names);
    install_zones(&mut world);
    let zones = world.resource::<Zones>();

    assert_eq!(ZoneLayerMask::NONE.value(), 0);
    assert_eq!(ZoneLayerMask::ALL.value(), u32::MAX);
    assert_eq!(ZoneLayerMask::DEFAULT.value(), 1);
    assert_eq!(ZoneLayerMask::name_to_layer(&zones, "Default").unwrap(), 0);
    assert_eq!(ZoneLayerMask::name_to_layer(&zones, "Environment").unwrap(), 1);
    assert_eq!(ZoneLayerMask::name_to_layer(&zones, "Missing").unwrap(), -1);
    assert!(ZoneLayerMask::name_to_layer(&zones, " ").is_err());

    assert_eq!(
        ZoneLayerMask::layer_to_name(&zones, 4).unwrap().as_deref(),
        Some("Audio")
    );
    assert_eq!(ZoneLayerMask::layer_to_name(&zones, 9).unwrap(), None);
    assert!(ZoneLayerMask::layer_to_name(&zones, -1).is_err());
    assert!(ZoneLayerMask::layer_to_name(&zones, 32).is_err());

    assert_eq!(ZoneLayerMask::get_mask(3).unwrap().value(), 8);
    assert!(ZoneLayerMask::get_mask(-1).is_err());
    assert!(ZoneLayerMask::get_mask(32).is_err());

    let mask = ZoneLayerMask::names_to_mask(&zones, ["Default", "Audio"]).unwrap();
    assert_eq!(u32::from(mask), 0b10001);
    assert!(ZoneLayerMask::names_to_mask(&zones, ["Unknown"]).is_err());
}

#[test]
fn zone_layer_names_follow_the_settings_from_the_next_prepare() {
    let mut world = World::new();
    install_zones(&mut world);
    assert_eq!(
        ZoneLayerMask::name_to_layer(&world.resource::<Zones>(), "Water").unwrap(),
        -1
    );

    let mut names = acacia_ecs::layers::ZoneLayerNames::default();
    names.set(7, "Water");
    world.insert_resource(names);
    assert_eq!(
        ZoneLayerMask::name_to_layer(&world.resource::<Zones>(), "Water").unwrap(),
        -1
    );
    prepare_zones(&mut world);
    let zones = world.resource::<Zones>();
    assert_eq!(ZoneLayerMask::name_to_layer(&zones, "Water").unwrap(), 7);
    assert_eq!(
        ZoneLayerMask::layer_to_name(&zones, 7).unwrap().as_deref(),
        Some("Water")
    );
}

#[test]
fn snapshot_revision_stays_constant_when_clean_and_advances_on_invalidation() {
    let (mut world, mix) = normalized_world();
    prepare_zones(&mut world);
    let rev0 = crate::engine::snapshot_3d(&world).revision();

    // No mutations -> no-op prepare.
    prepare_zones(&mut world);
    assert_eq!(crate::engine::snapshot_3d(&world).revision(), rev0);

    let p1 = profile_of(
        &mix,
        AudioMix {
            wet: SettingOverride::set(0.4),
            bus: SettingOverride::set(2),
            tint: SettingOverride::set(Color::WHITE),
        },
    );
    let id = AssetId::new();
    world.insert_resource(AssetServer::new());
    install_zones(&mut world);
    let handle = world
        .resource::<AssetServer>()
        .load_from_bytes::<ZoneProfile>(id, &encode_zone_profile(&p1).unwrap());

    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");

    let parent = world.spawn();
    world.add_component(parent, Transform3D::identity());
    world.add_component(parent, WorldTransform3D::identity());

    let child = world.spawn();
    world.add_component(child, Transform3D::identity());
    world.add_component(child, WorldTransform3D::identity());
    world.set_parent(child, parent);
    world.add_component(
        child,
        Zone3D {
            shape: ZoneShape3D::Box {
                size: Vector3::splat(2.0),
            },
            profile: handle.clone(),
            ..Zone3D::default()
        },
    );
    world.propagate_transforms_3d();

    prepare_zones(&mut world);
    let snap1 = crate::engine::snapshot_3d(&world);
    let rev1 = snap1.revision();
    assert!(rev1 > rev0);
    assert_eq!(snap1.zone_count(), 1);
    assert_eq!(
        snap1
            .query(Vec3::ZERO, ZoneLayerMask::ALL)
            .unwrap()
            .resolve(&mix, AudioMix::default(), None)
            .unwrap()
            .bus
            .value,
        2
    );

    // Repeating prepare does not bump revision.
    prepare_zones(&mut world);
    assert_eq!(crate::engine::snapshot_3d(&world).revision(), rev1);

    // Ancestor movement + propagation invalidates snapshot.
    world
        .get_component_mut::<Transform3D>(parent)
        .unwrap()
        .set_local_position(Vector3::new(100.0, 0.0, 0.0));
    world.propagate_transforms_3d();
    prepare_zones(&mut world);
    let snap2 = crate::engine::snapshot_3d(&world);
    assert!(snap2.revision() > rev1);
    assert_eq!(
        snap2
            .query(Vec3::ZERO, ZoneLayerMask::ALL)
            .unwrap()
            .resolve(&mix, AudioMix::default(), None)
            .unwrap()
            .bus
            .value,
        0
    );
    // Previously acquired snapshot remains immutable!
    assert_eq!(
        snap1
            .query(Vec3::ZERO, ZoneLayerMask::ALL)
            .unwrap()
            .resolve(&mix, AudioMix::default(), None)
            .unwrap()
            .bus
            .value,
        2
    );

    // Asset reload invalidates snapshot even with no ECS edits.
    let p2 = profile_of(
        &mix,
        AudioMix {
            wet: SettingOverride::set(0.8),
            bus: SettingOverride::set(7),
            tint: SettingOverride::set(Color::BLACK),
        },
    );
    world
        .resource::<AssetServer>()
        .perform_reload(id, &encode_zone_profile(&p2).unwrap())
        .unwrap();
    prepare_zones(&mut world);
    let snap3 = crate::engine::snapshot_3d(&world);
    assert!(snap3.revision() > snap2.revision());
    assert_eq!(
        snap3
            .query(Vec3::new(100.0, 0.0, 0.0), ZoneLayerMask::ALL)
            .unwrap()
            .resolve(&mix, AudioMix::default(), None)
            .unwrap()
            .bus
            .value,
        7
    );

    // Profile unload/missing keeps geometry in snapshot with 0 override blocks.
    assert!(acacia_loader::engine::handle_set_missing(&handle));
    prepare_zones(&mut world);
    let snap4 = crate::engine::snapshot_3d(&world);
    assert!(snap4.revision() > snap3.revision());
    assert_eq!(snap4.zone_count(), 1);
    assert!(
        snap4
            .query(Vec3::new(100.0, 0.0, 0.0), ZoneLayerMask::ALL)
            .unwrap()
            .contributions(&mix, None)
            .unwrap()
            .is_empty()
    );

    // Nonfinite point fails and layer mask NONE yields empty query.
    assert_eq!(
        snap4.query(Vec3::NAN, ZoneLayerMask::ALL).unwrap_err().code,
        ZoneErrorCode::InvalidValue
    );
    assert_eq!(
        snap4
            .query(Vec3::new(100.0, 0.0, 0.0), ZoneLayerMask::NONE)
            .unwrap()
            .resolve(&mix, AudioMix::default(), None)
            .unwrap(),
        AudioMix::default()
    );
}

#[test]
fn stale_bindings_and_schema_conflicts_fail_loudly() {
    let (mut world, mix) = normalized_world();
    let e = world.spawn();
    let profile = profile_of(&mix, AudioMix::default());
    set_zone(
        &mut world,
        e,
        Zone3D {
            shape: ZoneShape3D::Global,
            profile: loaded(profile),
            ..Zone3D::default()
        },
    );
    prepare_zones(&mut world);
    let query = query_zones_3d(&world, Vec3::ZERO, ZoneLayerMask::ALL).unwrap();
    // Advancing registry epoch (even re-registering the same schema) stales old bindings.
    let reg = world.resource::<ZoneOverrideRegistry>().clone();
    let batch = reg.begin_registration("norm-tests").unwrap();
    let _fresh = batch.register::<AudioMix>().unwrap();
    batch.commit().unwrap();
    assert_eq!(
        query.contributions(&mix, None).unwrap_err().code,
        ZoneErrorCode::StaleBinding
    );
    assert_eq!(
        query.resolve(&mix, AudioMix::default(), None).unwrap_err().code,
        ZoneErrorCode::StaleBinding
    );

    // Binding from a different registry also fails loudly.
    let other_reg = ZoneOverrideRegistry::default();
    let other_batch = other_reg.begin_registration("norm-tests").unwrap();
    let foreign_mix = other_batch.register::<AudioMix>().unwrap();
    other_batch.commit().unwrap();
    assert_eq!(
        query.contributions(&foreign_mix, None).unwrap_err().code,
        ZoneErrorCode::StaleBinding
    );

    // Schema mismatch on a live SettingBlock base fails with SchemaConflict.
    let fresh_mix = reg.register::<AudioMix>().unwrap();
    let dyn_wind = reg.bind(&Wind::schema().type_name).unwrap();
    let wrong_block = acacia_core::SettingBlock::try_from(&dyn_wind).unwrap();
    let dyn_mix = reg.bind(&AudioMix::schema().type_name).unwrap();
    assert_eq!(
        query.resolve(&dyn_mix, wrong_block, None).unwrap_err().code,
        ZoneErrorCode::SchemaConflict
    );
    assert_eq!(
        query.resolve(&fresh_mix, AudioMix::default(), None).unwrap(),
        AudioMix::default()
    );
}

#[test]
fn query_buffer_enforces_capacity_and_never_reallocates() {
    let (mut world, mix) = normalized_world();
    let profile = loaded(profile_of(&mix, AudioMix::default()));
    for _ in 0..3 {
        let e = world.spawn();
        set_zone(
            &mut world,
            e,
            Zone3D {
                shape: ZoneShape3D::Global,
                profile: profile.clone(),
                ..Zone3D::default()
            },
        );
    }
    prepare_zones(&mut world);
    let snap = crate::engine::snapshot_3d(&world);

    let mut small = ZoneQueryBuffer::new(2).unwrap();
    assert_eq!(small.capacity(), 2);
    let err = snap.query_into(Vec3::ZERO, ZoneLayerMask::ALL, &mut small).unwrap_err();
    assert_eq!(err.code, ZoneErrorCode::InsufficientCapacity);
    assert_eq!(small.capacity(), 2);

    small.reserve(3).unwrap();
    assert!(small.capacity() >= 3);
    let query = snap.query_into(Vec3::ZERO, ZoneLayerMask::ALL, &mut small).unwrap();
    assert_eq!(query.contributions(&mix, None).unwrap().len(), 3);
    assert_eq!(query.snapshot_revision(), snap.revision());
}

#[test]
fn query_buffer_sizes_the_allocator_refuses_fail_and_keep_the_buffer() {
    const REFUSED: usize = 1 << 20;
    for capacity in [usize::MAX, REFUSED] {
        let created = acacia_benchmark_support::refusing_allocations_over(REFUSED, || ZoneQueryBuffer::new(capacity));
        assert_eq!(created.unwrap_err().code, ZoneErrorCode::InvalidValue, "{capacity}");

        let mut buffer = ZoneQueryBuffer::new(2).unwrap();
        let reserved = acacia_benchmark_support::refusing_allocations_over(REFUSED, || buffer.reserve(capacity));
        assert_eq!(reserved.unwrap_err().code, ZoneErrorCode::InvalidValue, "{capacity}");
        assert_eq!(buffer.capacity(), 2, "{capacity}");
        buffer.reserve(4).unwrap();
        assert!(buffer.capacity() >= 4, "{capacity}");
    }
}

#[test]
fn normalized_resolution_priority_coverage_eligibility_step_and_linear_color() {
    let (mut world, mix) = normalized_world();
    let reg = world.resource::<ZoneOverrideRegistry>().clone();

    let spawn_mix = |w: &mut World, priority: i32, weight: f32, value: AudioMix| {
        let e = w.spawn();
        let p = profile_of(&mix, value);
        set_zone(
            w,
            e,
            Zone3D {
                shape: ZoneShape3D::Global,
                priority,
                weight,
                profile: loaded(p),
                ..Zone3D::default()
            },
        );
        e
    };

    // High-priority zone covers 0.25 (eligible), leaving 0.75 for two equal low-priority zones.
    spawn_mix(
        &mut world,
        10,
        0.25,
        AudioMix {
            wet: SettingOverride::set(1.0),
            bus: SettingOverride::set(10),
            tint: SettingOverride::set(Color::WHITE),
        },
    );
    // Ineligible source at same priority 10 must be excluded before coverage calculation.
    spawn_mix(
        &mut world,
        10,
        1.0,
        AudioMix {
            wet: SettingOverride::set(0.0),
            bus: SettingOverride::set(99),
            tint: SettingOverride::set(Color::BLACK),
        },
    );
    // Two full lower-priority sources tie at priority 1 (0.75 * 0.5 = 0.375 each).
    let low1 = spawn_mix(
        &mut world,
        1,
        1.0,
        AudioMix {
            wet: SettingOverride::set(0.5),
            bus: SettingOverride::set(1),
            tint: SettingOverride::inherit(Color::BLACK),
        },
    );
    let low2 = spawn_mix(
        &mut world,
        1,
        1.0,
        AudioMix {
            wet: SettingOverride::inherit(0.0),
            bus: SettingOverride::set(2),
            tint: SettingOverride::set(Color::WHITE),
        },
    );
    assert!(low1 < low2);

    prepare_zones(&mut world);
    let query = query_zones_3d(&world, Vec3::ZERO, ZoneLayerMask::ALL).unwrap();
    let pred = |v: &AudioMix| v.bus.value != 99;
    let contributions = query.contributions(&mix, Some(&pred)).unwrap();
    assert_eq!(contributions.len(), 3);
    assert_eq!(contributions[0].source, low1);
    assert!((contributions[0].resolved_weight - 0.375).abs() < 1e-12);
    assert_eq!(contributions[1].source, low2);
    assert!((contributions[1].resolved_weight - 0.375).abs() < 1e-12);
    assert!((contributions[2].resolved_weight - 0.25).abs() < 1e-12);

    let base = AudioMix {
        wet: SettingOverride::inherit(0.0),
        bus: SettingOverride::inherit(0),
        tint: SettingOverride::inherit(Color::BLACK),
    };
    let resolved = query.resolve(&mix, base, Some(&pred)).unwrap();
    // wet overridden by high(0.25 * 1.0) and low1(0.375 * 0.5); low2 unset leaves residual base share (0.375 * 0.0)
    assert!((resolved.wet.value - (0.25 + 0.1875)).abs() < 1e-6);
    assert!(!resolved.wet.overrides);
    // Step: bus weights: low1=0.375, low2=0.375, high=0.25, base=0.0 -> max < 0.5 so keeps base!
    assert_eq!(resolved.bus.value, 0);

    // Also test exact 0.5 Step tie between base and single source (source wins).
    let (mut world2, mix2) = normalized_world();
    let e = world2.spawn();
    let p = profile_of(
        &mix2,
        AudioMix {
            wet: SettingOverride::set(1.0),
            bus: SettingOverride::set(42),
            tint: SettingOverride::set(Color::WHITE),
        },
    );
    set_zone(
        &mut world2,
        e,
        Zone3D {
            shape: ZoneShape3D::Global,
            weight: 0.5,
            profile: loaded(p),
            ..Zone3D::default()
        },
    );
    prepare_zones(&mut world2);
    let q2 = ZoneQuery::Query3D(query_zones_3d(&world2, Vec3::ZERO, ZoneLayerMask::ALL).unwrap());
    assert_eq!(q2.dimension(), ZoneDimension::ThreeD);
    let dyn_mix = reg.bind(&AudioMix::schema().type_name);
    assert!(dyn_mix.is_ok());
    let dyn_mix2 = world2
        .resource::<ZoneOverrideRegistry>()
        .bind("acacia.zone.tests.AudioMix")
        .unwrap();
    let block_out = q2
        .resolve(&dyn_mix2, AudioMix::default().encode_fields().unwrap(), None)
        .unwrap();
    assert_eq!(block_out.get("bus").unwrap().value, SettingValue::Int(42));
    assert_eq!(q2.resolve(&mix2, AudioMix::default(), None).unwrap().bus.value, 42);

    let r_tint = q2.resolve(&mix2, AudioMix::default(), None).unwrap().tint.value;
    let expected = Color::from_linear(Vector4::new(0.5, 0.5, 0.5, 0.5));
    assert!((r_tint.r() - expected.r()).abs() < 1e-6);
    assert!((r_tint.a() - 0.5).abs() < 1e-6);
}

#[test]
fn defensive_preparation_clamps_negative_blend_and_omits_nonfinite_with_diagnostics() {
    let logs = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::registry().with(WarningSink(logs.clone()));
    acacia_tracing_test_support::with_subscriber(subscriber, || {
        let (mut world, mix) = normalized_world();
        let profile = loaded(profile_of(
            &mix,
            AudioMix {
                wet: SettingOverride::set(1.0),
                bus: SettingOverride::set(5),
                tint: SettingOverride::set(Color::WHITE),
            },
        ));
        let bad_weight = world.spawn();
        set_zone(
            &mut world,
            bad_weight,
            Zone3D {
                shape: ZoneShape3D::Global,
                weight: f32::NAN,
                profile: profile.clone(),
                ..Zone3D::default()
            },
        );
        let clamped_neg_blend = world.spawn();
        set_zone(
            &mut world,
            clamped_neg_blend,
            Zone3D {
                shape: ZoneShape3D::Sphere { radius: 1.0 },
                blend_distance: -2.0,
                weight: 2.5,
                profile,
                ..Zone3D::default()
            },
        );
        world.add_component(clamped_neg_blend, transform(Vec3::ZERO));
        prepare_zones(&mut world);
        let snap = crate::engine::snapshot_3d(&world);
        assert_eq!(snap.zone_count(), 1);
        // Inside sphere -> clamped weight 1.0 applies; just outside -> negative blend treated as hard edge 0!
        assert_eq!(
            snap.query(Vec3::ZERO, ZoneLayerMask::ALL)
                .unwrap()
                .resolve(&mix, AudioMix::default(), None)
                .unwrap()
                .bus
                .value,
            5
        );
        assert_eq!(
            snap.query(Vec3::new(1.1, 0.0, 0.0), ZoneLayerMask::ALL)
                .unwrap()
                .resolve(&mix, AudioMix::default(), None)
                .unwrap()
                .bus
                .value,
            0
        );
    });
    assert!(!logs.lock().unwrap().is_empty());
}
