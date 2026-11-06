use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use glam::{Vec2, Vec3};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

use super::*;

/// Counts the warnings raised on the current thread.
#[derive(Clone, Default)]
struct WarnCount(Arc<AtomicUsize>);

impl<S: Subscriber> Layer<S> for WarnCount {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        if *event.metadata().level() == tracing::Level::WARN {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
}

fn profile(distance: f32) -> DiffusionProfile {
    DiffusionProfile {
        scatter_distance: distance,
        ..DiffusionProfile::default()
    }
}

/// A table with every slot taken, and the ids in slot order.
fn full_table() -> (DiffusionProfileTable, Vec<AssetId>) {
    let mut table = DiffusionProfileTable::new();
    let ids: Vec<AssetId> = (0..DIFFUSION_PROFILE_SLOTS - 1)
        .map(|_| AssetId::new())
        .collect();
    for id in &ids {
        table.insert(*id, profile(0.001));
    }
    (table, ids)
}

#[test]
fn profiles_take_slots_from_one_up() {
    let mut table = DiffusionProfileTable::new();
    let (skin, wax) = (AssetId::new(), AssetId::new());

    assert_eq!(table.insert(skin, profile(0.004)), 1);
    assert_eq!(table.insert(wax, profile(0.01)), 2);

    assert_eq!(table.slot(skin), 1);
    assert_eq!(table.slot(wax), 2);
    assert_eq!(table.slot(AssetId::new()), 0);
    assert_eq!(table.len(), 2);
    assert_eq!(table.profile(2), Some((wax, &profile(0.01))));
    assert_eq!(table.profile(0), None);
    assert_eq!(table.profile(3), None);
}

#[test]
fn a_profile_inserted_again_keeps_its_slot_and_takes_the_new_values() {
    let mut table = DiffusionProfileTable::new();
    let (skin, wax) = (AssetId::new(), AssetId::new());
    table.insert(skin, profile(0.004));
    table.insert(wax, profile(0.01));

    assert_eq!(table.insert(skin, profile(0.002)), 1);

    assert_eq!(table.profile(1), Some((skin, &profile(0.002))));
    assert_eq!(table.len(), 2);
}

#[test]
fn a_removed_profile_frees_its_slot_and_the_others_stay() {
    let mut table = DiffusionProfileTable::new();
    let ids: Vec<AssetId> = (0..3).map(|_| AssetId::new()).collect();
    for id in &ids {
        table.insert(*id, profile(0.001));
    }

    assert!(table.remove(ids[0]));
    assert!(!table.remove(ids[0]));
    assert_eq!(table.slot(ids[0]), 0);
    assert_eq!(table.slot(ids[1]), 2);
    assert_eq!(table.slot(ids[2]), 3);

    let next = AssetId::new();
    assert_eq!(table.insert(next, profile(0.001)), 1);
}

#[test]
fn a_profile_beyond_the_last_slot_scatters_no_light() {
    let (mut table, ids) = full_table();
    assert_eq!(table.slot(ids[14]), 15);

    let late = AssetId::new();
    let warnings = WarnCount::default();
    let subscriber = tracing_subscriber::registry().with(warnings.clone());
    tracing::subscriber::with_default(subscriber, || {
        assert_eq!(table.insert(late, profile(0.001)), 0);
        assert_eq!(table.insert(late, profile(0.001)), 0);
    });
    assert_eq!(
        warnings.0.load(Ordering::SeqCst),
        1,
        "one warning per profile left out"
    );
    assert_eq!(table.slot(late), 0);
    assert_eq!(table.len(), DIFFUSION_PROFILE_SLOTS - 1);

    table.remove(ids[3]);
    assert_eq!(table.insert(late, profile(0.001)), 4);
}

#[test]
fn every_slot_packs_for_the_shading() {
    let mut table = DiffusionProfileTable::new();
    let skin = DiffusionProfile {
        scatter_color: Vec3::new(1.0, 0.5, 0.25),
        scatter_distance: 0.004,
        transmission_tint: Vec3::new(0.9, 0.3, 0.2),
        ior: 1.33,
        thickness_range: Vec2::new(0.001, 0.01),
    };
    let id = AssetId::new();
    table.insert(AssetId::new(), profile(0.001));
    table.insert(id, skin);
    table.remove(table.profile(1).unwrap().0);

    let gpu = table.gpu_profiles();

    assert_eq!(gpu.len(), DIFFUSION_PROFILE_SLOTS);
    assert_eq!(std::mem::size_of_val(&gpu), DIFFUSION_PROFILE_SLOTS * 48);
    assert_eq!(gpu[0], GpuDiffusionProfile::default());
    assert_eq!(gpu[1], GpuDiffusionProfile::default());
    let radius = burley_radius(DIFFUSION_PROFILE_ENERGY, 0.004);
    assert_eq!(gpu[2].scatter, [0.004, 0.002, 0.001, radius]);
    assert_eq!(gpu[2].transmission, [0.9, 0.3, 0.2, 1.33]);
    assert_eq!(gpu[2].thickness, [0.001, 0.01, 0.0, 0.0]);
    assert!(
        gpu[3..]
            .iter()
            .all(|slot| *slot == GpuDiffusionProfile::default())
    );
}

#[test]
fn a_non_scattering_profile_has_zero_radius_and_keeps_its_transmission() {
    let profile = DiffusionProfile {
        scatter_color: Vec3::ZERO,
        ..DiffusionProfile::default()
    };
    let mut table = DiffusionProfileTable::new();
    let slot = table.insert(AssetId::new(), profile);
    let gpu = table.gpu_profiles();
    assert_eq!(gpu[usize::from(slot)].scatter, [0.0; 4]);
    assert_eq!(gpu[usize::from(slot)].transmission, [1.0, 1.0, 1.0, 1.4]);
    assert_eq!(table.profile(u8::MAX), None);
}
